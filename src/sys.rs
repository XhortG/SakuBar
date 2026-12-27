//! Lightweight native Win32 OS integration (zero external crates):
//! - Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) for zero orphan child processes
//! - Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) for encrypted API key storage
//! - Atomic file write (`tmp` + `sync_all` + `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`)
//! - Native Windows File Open dialog (`GetOpenFileNameW` from `comdlg32.dll`)
//! - Multi-monitor enumeration (`EnumDisplayMonitors` + `GetMonitorInfoW`)
//! - Windows Startup registry toggle (`HKCU\...\Run` + `StartupApproved\Run` cleanup)
//! - Native media keys, gentle chime sound, input language, fullscreen detection
//! - Native Unicode clipboard with Windows privacy & history guards
//! - Offline Windows.Media.Ocr Smart OCR & safe env-based Gemini AI Ask in background threads

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// Posted by the Smart OCR worker thread to hide (`wParam = 1`) or restore (`wParam = 0`)
/// the notch window strictly on the UI thread (keeps `HostState.last_hidden` in sync).
pub const WM_OCR_VISIBILITY: u32 = 0x8003; // WM_APP + 3

#[derive(Debug, Clone)]
pub struct MonitorDesc {
    pub index: usize,
    pub label: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub dpi_scale: f32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
}

/// Live Windows PC hardware telemetry (CPU %, RAM load/GB, uptime).
#[derive(Debug, Clone, Copy)]
pub struct PcTelemetry {
    pub cpu_percent: f32,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub uptime_mins: u64,
}

impl Default for PcTelemetry {
    fn default() -> Self {
        Self {
            cpu_percent: 0.0,
            ram_percent: 0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            uptime_mins: 0,
        }
    }
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::Write;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;

    type HWND = *mut c_void;
    type HANDLE = *mut c_void;
    type HKEY = *mut c_void;
    type HDC = *mut c_void;
    type HMONITOR = *mut c_void;
    type HKL = *mut c_void;

    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const GMEM_ZEROINIT: u32 = 0x0040;
    const MONITORINFOF_PRIMARY: u32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    const LOGPIXELSX: i32 = 88;
    const MDT_EFFECTIVE_DPI: u32 = 0;
    const GWL_STYLE: i32 = -16;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const SRCCOPY: u32 = 0x00CC_0020;
    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const AC_SRC_OVER: u8 = 0x00;
    const AC_SRC_ALPHA: u8 = 0x01;
    const ULW_ALPHA: u32 = 0x0000_0002;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const IDC_CROSS: *const u16 = 32515usize as *const u16;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_SETCURSOR: u32 = 0x0020;
    const VK_ESCAPE: usize = 0x1B;

    const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
    const KEY_READ: u32 = 0x0002_0019;
    const KEY_WRITE: u32 = 0x0002_0006;
    const REG_SZ: u32 = 1;

    const VK_MEDIA_NEXT_TRACK: u8 = 0xB0;
    const VK_MEDIA_PREV_TRACK: u8 = 0xB1;
    const VK_MEDIA_PLAY_PAUSE: u8 = 0xB3;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const MB_ICONASTERISK: u32 = 0x0000_0040;
    const SW_SHOWNORMAL: i32 = 1;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x01;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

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
    struct DATA_BLOB {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[repr(C)]
    struct JOBOBJECT_BASIC_LIMIT_INFORMATION {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct IO_COUNTERS {
        read_op: u64,
        write_op: u64,
        other_op: u64,
        read_bytes: u64,
        write_bytes: u64,
        other_bytes: u64,
    }

    #[repr(C)]
    struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        basic_limit_information: JOBOBJECT_BASIC_LIMIT_INFORMATION,
        io_info: IO_COUNTERS,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[repr(C)]
    struct OPENFILENAMEW {
        l_struct_size: u32,
        hwnd_owner: HWND,
        h_instance: HANDLE,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *const c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[repr(C)]
    struct LASTINPUTINFO {
        cb_size: u32,
        dw_time: u32,
    }

    #[repr(C)]
    struct MEMORYSTATUSEX {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID {
        data1: 0xBCDE_0395,
        data2: 0xE52F,
        data3: 0x467C,
        data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
    };
    const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID {
        data1: 0xA956_64D2,
        data2: 0x9614,
        data3: 0x4F35,
        data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
    };
    const IID_IAUDIO_METER_INFORMATION: GUID = GUID {
        data1: 0xC022_16F6,
        data2: 0x8C67,
        data3: 0x4B5B,
        data4: [0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64],
    };
    const IID_IAUDIO_ENDPOINT_VOLUME: GUID = GUID {
        data1: 0x5CDF_2C82,
        data2: 0x841E,
        data3: 0x4546,
        data4: [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
    };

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
    struct DROPFILES {
        p_files: u32,
        pt: POINT,
        f_nc: i32,
        f_wide: i32,
    }

    #[repr(C)]
    struct PROPERTYKEY {
        fmtid: GUID,
        pid: u32,
    }

    #[repr(C)]
    struct PROPVARIANT {
        vt: u16,
        w1: u16,
        w2: u16,
        w3: u16,
        data1: usize,
        data2: usize,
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
    struct WNDCLASSW {
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(HWND, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HANDLE,
        h_icon: HANDLE,
        h_cursor: HANDLE,
        hbr_background: HANDLE,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: POINT,
    }

    const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 14,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> HANDLE;
        fn GetCurrentProcess() -> HANDLE;
        fn SetProcessWorkingSetSize(h_process: HANDLE, min: usize, max: usize) -> i32;
        fn K32EmptyWorkingSet(h_process: HANDLE) -> i32;
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> HANDLE;
        fn GlobalLock(h_mem: HANDLE) -> *mut c_void;
        fn GlobalUnlock(h_mem: HANDLE) -> i32;
        fn GlobalSize(h_mem: HANDLE) -> usize;
        fn GlobalFree(h_mem: HANDLE) -> HANDLE;
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
        fn MoveFileExW(lp_existing: *const u16, lp_new: *const u16, dw_flags: u32) -> i32;
        fn CreateJobObjectW(lp_attrs: *const c_void, lp_name: *const u16) -> HANDLE;
        fn SetInformationJobObject(
            h_job: HANDLE,
            info_class: u32,
            info: *const c_void,
            info_len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: HANDLE, h_process: HANDLE) -> i32;
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn GlobalMemoryStatusEx(buf: *mut MEMORYSTATUSEX) -> i32;
        fn GetTickCount64() -> u64;
        fn GetTickCount() -> u32;
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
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
        ) -> HANDLE;
        fn SelectObject(hdc: HDC, h: HANDLE) -> HANDLE;
        fn DeleteObject(ho: HANDLE) -> i32;
        fn BitBlt(
            hdc: HDC,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: HDC,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> i32;
        fn GdiFlush() -> i32;
        fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DATA_BLOB,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DATA_BLOB,
            pv_reserved: *mut c_void,
            p_prompt_struct: *const c_void,
            dw_flags: u32,
            p_data_out: *mut DATA_BLOB,
        ) -> i32;
        fn CryptUnprotectData(
            p_data_in: *const DATA_BLOB,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DATA_BLOB,
            pv_reserved: *mut c_void,
            p_prompt_struct: *const c_void,
            dw_flags: u32,
            p_data_out: *mut DATA_BLOB,
        ) -> i32;
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn OpenClipboard(hwnd_new_owner: HWND) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(u_format: u32) -> HANDLE;
        fn SetClipboardData(u_format: u32, h_mem: HANDLE) -> HANDLE;
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn GetClipboardSequenceNumber() -> u32;
        fn EnumDisplayMonitors(
            hdc: HDC,
            lprc_clip: *const RECT,
            lpfn_enum: unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, isize) -> i32,
            dw_data: isize,
        ) -> i32;
        fn GetMonitorInfoW(h_monitor: HMONITOR, lpmi: *mut MONITORINFO) -> i32;
        fn MonitorFromWindow(hwnd: HWND, dw_flags: u32) -> HMONITOR;
        fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> HMONITOR;
        fn GetForegroundWindow() -> HWND;
        fn GetDesktopWindow() -> HWND;
        fn GetShellWindow() -> HWND;
        fn GetClassNameW(hwnd: HWND, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> isize;
        fn IsZoomed(hwnd: HWND) -> i32;
        fn IsWindow(hwnd: HWND) -> i32;
        fn GetWindowRect(hwnd: HWND, lp_rect: *mut RECT) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, lpdw_process_id: *mut u32) -> u32;
        fn GetKeyboardLayout(id_thread: u32) -> HKL;
        fn GetAsyncKeyState(v_key: i32) -> i16;
        fn GetLastInputInfo(plii: *mut LASTINPUTINFO) -> i32;
        fn keybd_event(b_vk: u8, b_scan: u8, dw_flags: u32, dw_extra_info: usize);
        fn MessageBeep(u_type: u32) -> i32;
        fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> i32;
        fn PostMessageW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn GetDC(hwnd: HWND) -> HDC;
        fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
        fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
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
            h_menu: HANDLE,
            h_instance: HANDLE,
            lp_param: *mut c_void,
        ) -> HWND;
        fn DestroyWindow(hwnd: HWND) -> i32;
        fn DefWindowProcW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(lp_msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const MSG) -> i32;
        fn DispatchMessageW(lp_msg: *const MSG) -> isize;
        fn PostQuitMessage(n_exit_code: i32);
        fn SetForegroundWindow(hwnd: HWND) -> i32;
        fn SetCapture(hwnd: HWND) -> HWND;
        fn ReleaseCapture() -> i32;
        fn LoadCursorW(h_instance: HANDLE, lp_cursor_name: *const u16) -> HANDLE;
        fn SetCursor(h_cursor: HANDLE) -> HANDLE;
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
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            h_key: HKEY,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut HKEY,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: HKEY,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            h_key: HKEY,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(h_key: HKEY, lp_value_name: *const u16) -> i32;
        fn RegCloseKey(h_key: HKEY) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: HWND,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> HANDLE;
    }

    static JOB_HANDLE: OnceLock<usize> = OnceLock::new();
    static TMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn path_to_wide(p: &Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Binds this process tree to a Windows Job Object with KILL_ON_JOB_CLOSE so no helper
    /// child process can ever remain orphaned in Task Manager after exit.
    pub fn init_process_job() {
        let _ = JOB_HANDLE.get_or_init(|| unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            AssignProcessToJobObject(job, GetCurrentProcess());
            job as usize
        });
    }

    /// Writes `bytes` atomically to `path` via a PID+counter unique sibling `.tmp` file +
    /// `sync_all()` + `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)` so config/data files
    /// cannot corrupt on crash or collide across concurrent writes.
    pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let seq = TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(format!(".{}.{}.tmp", std::process::id(), seq));
        let tmp = PathBuf::from(tmp_os);
        {
            let mut f = File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        let src_w = path_to_wide(&tmp);
        let dst_w = path_to_wide(path);
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            Ok(())
        } else {
            let err = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }

    /// Encrypts secret bytes with Windows DPAPI (bound to the current Windows user account).
    pub fn dpapi_protect(plain: &[u8]) -> Option<Vec<u8>> {
        if plain.is_empty() {
            return Some(Vec::new());
        }
        unsafe {
            let mut buf = plain.to_vec();
            let in_blob = DATA_BLOB {
                cb_data: buf.len() as u32,
                pb_data: buf.as_mut_ptr(),
            };
            let mut out_blob = DATA_BLOB {
                cb_data: 0,
                pb_data: null_mut(),
            };
            let ok = CryptProtectData(
                &in_blob,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            );
            if ok != 0 && !out_blob.pb_data.is_null() {
                let slice =
                    std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
                let result = slice.to_vec();
                LocalFree(out_blob.pb_data as *mut c_void);
                Some(result)
            } else {
                None
            }
        }
    }

    /// Decrypts bytes previously encrypted with `dpapi_protect`.
    pub fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
        if cipher.is_empty() {
            return Some(Vec::new());
        }
        unsafe {
            let mut buf = cipher.to_vec();
            let in_blob = DATA_BLOB {
                cb_data: buf.len() as u32,
                pb_data: buf.as_mut_ptr(),
            };
            let mut out_blob = DATA_BLOB {
                cb_data: 0,
                pb_data: null_mut(),
            };
            let ok = CryptUnprotectData(
                &in_blob,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            );
            if ok != 0 && !out_blob.pb_data.is_null() {
                let slice =
                    std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
                let result = slice.to_vec();
                LocalFree(out_blob.pb_data as *mut c_void);
                Some(result)
            } else {
                None
            }
        }
    }

    /// Opens a native Windows file picker dialog (`GetOpenFileNameW`) owned by `owner_hwnd`
    /// for pinning real files to Shelf.
    pub fn pick_file_dialog_owned(owner_hwnd: usize) -> Option<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        unsafe {
            let mut file_buf = vec![0u16; 4096];
            let filter: Vec<u16> = "All Files (*.*)\0*.*\0\0".encode_utf16().collect();
            let title = to_wide("Pin a file to SakuBar Shelf");
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.l_struct_size = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwnd_owner = owner_hwnd as HWND;
            ofn.lpstr_filter = filter.as_ptr();
            ofn.lpstr_file = file_buf.as_mut_ptr();
            ofn.n_max_file = file_buf.len() as u32;
            ofn.lpstr_title = title.as_ptr();
            ofn.flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
            if GetOpenFileNameW(&mut ofn) != 0 {
                let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
                if len > 0 {
                    return Some(PathBuf::from(std::ffi::OsString::from_wide(
                        &file_buf[..len],
                    )));
                }
            }
            None
        }
    }

    /// Opens an unowned native Windows file picker dialog (`GetOpenFileNameW`).
    pub fn pick_file_dialog() -> Option<PathBuf> {
        pick_file_dialog_owned(0)
    }

    pub fn primary_screen_width() -> f32 {
        unsafe { GetSystemMetrics(SM_CXSCREEN).max(800) as f32 }
    }

    /// Aggressively trims unused working-set pages on Windows so Task Manager RAM stays minimal.
    pub fn trim_memory() {
        unsafe {
            let proc = GetCurrentProcess();
            SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
            K32EmptyWorkingSet(proc);
        }
    }

    static SHCORE_GET_DPI: OnceLock<usize> = OnceLock::new();

    unsafe fn fallback_system_dpi_scale() -> f32 {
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

    unsafe fn monitor_dpi_scale(hmon: HMONITOR) -> f32 {
        let ptr = *SHCORE_GET_DPI.get_or_init(|| {
            let hmod = LoadLibraryW(to_wide("shcore.dll").as_ptr());
            if hmod.is_null() {
                return 0;
            }
            GetProcAddress(hmod, b"GetDpiForMonitor\0".as_ptr()) as usize
        });
        if ptr != 0 && !hmon.is_null() {
            type FnGetDpiForMonitor =
                unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;
            let f: FnGetDpiForMonitor = std::mem::transmute(ptr);
            let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
            if f(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) >= 0 && dpi_x >= 72 {
                return (dpi_x as f32 / 96.0).clamp(1.0, 4.0);
            }
        }
        fallback_system_dpi_scale()
    }

    unsafe extern "system" fn enum_mon_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        data: isize,
    ) -> i32 {
        // SAFETY: `data` points to the stack-local `Vec<MonitorDesc>` in `enumerate_monitors`.
        let list = &mut *(data as *mut Vec<MonitorDesc>);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let idx = list.len();
            let w = mi.rc_monitor.right - mi.rc_monitor.left;
            let h = mi.rc_monitor.bottom - mi.rc_monitor.top;
            let is_primary = (mi.dw_flags & MONITORINFOF_PRIMARY) != 0;
            let dpi_scale = monitor_dpi_scale(hmon);
            let label = if is_primary {
                format!("Main screen ({}x{})", w, h)
            } else {
                format!("Screen {} ({}x{})", idx + 1, w, h)
            };
            list.push(MonitorDesc {
                index: idx,
                label,
                left: mi.rc_monitor.left,
                top: mi.rc_monitor.top,
                right: mi.rc_monitor.right,
                bottom: mi.rc_monitor.bottom,
                work_left: mi.rc_work.left,
                work_top: mi.rc_work.top,
                work_right: mi.rc_work.right,
                work_bottom: mi.rc_work.bottom,
                dpi_scale,
                is_primary,
            });
        }
        1
    }

    pub fn enumerate_monitors() -> Vec<MonitorDesc> {
        let mut list: Vec<MonitorDesc> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                enum_mon_cb,
                &mut list as *mut Vec<MonitorDesc> as isize,
            );
        }
        if list.is_empty() {
            let w = primary_screen_width() as i32;
            let h = unsafe { GetSystemMetrics(SM_CYSCREEN).max(600) };
            let dpi_scale = unsafe { fallback_system_dpi_scale() };
            list.push(MonitorDesc {
                index: 0,
                label: format!("Main screen ({}x{})", w, h),
                left: 0,
                top: 0,
                right: w,
                bottom: h,
                work_left: 0,
                work_top: 0,
                work_right: w,
                work_bottom: (h - 40).max(400),
                dpi_scale,
                is_primary: true,
            });
        }
        list
    }

    fn normalize_exe_cmp(s: &str) -> String {
        s.trim()
            .trim_matches('"')
            .trim()
            .replace('/', "\\")
            .to_ascii_lowercase()
    }

    pub fn get_startup_enabled() -> bool {
        use std::os::windows::ffi::OsStringExt;
        unsafe {
            let sub = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
            let name = to_wide("SakuBar");
            let mut hkey: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return false;
            }
            let mut ty = 0u32;
            let mut size = 0u32;
            let rc = RegQueryValueExW(
                hkey,
                name.as_ptr(),
                null_mut(),
                &mut ty,
                null_mut(),
                &mut size,
            );
            if rc != 0 || size < 2 || ty != REG_SZ {
                RegCloseKey(hkey);
                return false;
            }
            let mut buf = vec![0u16; (size as usize + 1) / 2];
            let mut read_size = (buf.len() * 2) as u32;
            let rc2 = RegQueryValueExW(
                hkey,
                name.as_ptr(),
                null_mut(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut read_size,
            );
            RegCloseKey(hkey);
            if rc2 != 0 || read_size < 2 {
                return false;
            }
            let u16_len = (read_size as usize / 2).min(buf.len());
            let trimmed_len = buf[..u16_len]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(u16_len);
            let reg_val = std::ffi::OsString::from_wide(&buf[..trimmed_len])
                .to_string_lossy()
                .to_string();
            let cur_exe = match std::env::current_exe() {
                Ok(p) => p.to_string_lossy().to_string(),
                Err(_) => return false,
            };
            if normalize_exe_cmp(&reg_val) != normalize_exe_cmp(&cur_exe) {
                return false;
            }

            // Check Task Manager StartupApproved\Run override (first byte 0x02 / 0x06 = enabled)
            let appr = to_wide(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            );
            let mut h_appr: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, appr.as_ptr(), 0, KEY_READ, &mut h_appr) == 0 {
                let mut appr_ty = 0u32;
                let mut blob = [0u8; 32];
                let mut blob_len = blob.len() as u32;
                let rc_appr = RegQueryValueExW(
                    h_appr,
                    name.as_ptr(),
                    null_mut(),
                    &mut appr_ty,
                    blob.as_mut_ptr(),
                    &mut blob_len,
                );
                RegCloseKey(h_appr);
                if rc_appr == 0 && blob_len >= 1 {
                    return blob[0] == 0x02 || blob[0] == 0x06;
                }
            }
            true
        }
    }

    pub fn set_startup_enabled(enable: bool) -> bool {
        unsafe {
            let sub = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
            let name = to_wide("SakuBar");
            let mut hkey: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_WRITE, &mut hkey) != 0 {
                return false;
            }
            let ok = if enable {
                let exe = std::env::current_exe()
                    .map(|p| format!("\"{}\"", p.display()))
                    .unwrap_or_default();
                if exe.is_empty() {
                    false
                } else {
                    let wide = to_wide(&exe);
                    RegSetValueExW(
                        hkey,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        wide.as_ptr() as *const u8,
                        (wide.len() * 2) as u32,
                    ) == 0
                }
            } else {
                let rc = RegDeleteValueW(hkey, name.as_ptr());
                rc == 0 || rc == ERROR_FILE_NOT_FOUND
            };
            RegCloseKey(hkey);

            // Clear Task Manager StartupApproved\Run override on both enable and disable
            let appr = to_wide(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            );
            let mut h_appr: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, appr.as_ptr(), 0, KEY_WRITE, &mut h_appr) == 0 {
                RegDeleteValueW(h_appr, name.as_ptr());
                RegCloseKey(h_appr);
            }
            ok
        }
    }

    pub fn send_media_key(action: MediaAction) {
        let vk = match action {
            MediaAction::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaAction::Next => VK_MEDIA_NEXT_TRACK,
            MediaAction::Prev => VK_MEDIA_PREV_TRACK,
        };
        unsafe {
            keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY, 0);
            keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
        }
    }

    pub fn play_chime() {
        unsafe {
            MessageBeep(MB_ICONASTERISK);
        }
    }

    /// Opens an `https://` or `http://` web URL in the user's default browser.
    pub fn open_url(url: &str) {
        let trimmed = url.trim();
        if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
            return;
        }
        unsafe {
            let verb = to_wide("open");
            let target = to_wide(trimmed);
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// Safely opens an existing local file or folder (rejects missing files, URLs, and scripts).
    pub fn open_path(path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains("://") {
            return;
        }
        let p = Path::new(trimmed);
        if !p.exists() {
            return;
        }
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let low = ext.to_ascii_lowercase();
            if matches!(
                low.as_str(),
                "exe"
                    | "lnk"
                    | "hta"
                    | "com"
                    | "pif"
                    | "jse"
                    | "vbe"
                    | "wsf"
                    | "wsh"
                    | "reg"
                    | "msc"
                    | "cpl"
                    | "jar"
                    | "bat"
                    | "cmd"
                    | "ps1"
                    | "vbs"
                    | "js"
                    | "scr"
                    | "msi"
            ) {
                crate::logger::warn("Blocked direct execution of executable/script from Shelf");
                return;
            }
        }
        unsafe {
            let verb = to_wide("open");
            let target = to_wide(trimmed);
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// Opens Windows Explorer with the given existing file selected (`explorer.exe /select,"<path>"`).
    pub fn reveal_in_explorer(path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains("://") || !Path::new(trimmed).exists() {
            return;
        }
        let arg = format!("/select,\"{}\"", trimmed.replace('"', ""));
        unsafe {
            let verb = to_wide("open");
            let exe = to_wide("explorer.exe");
            let params = to_wide(&arg);
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                exe.as_ptr(),
                params.as_ptr(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// True when the user is holding `Ctrl` without `Alt` (triggers Ghost click-through mode).
    pub fn is_ctrl_only_held() -> bool {
        unsafe { (GetAsyncKeyState(0x11) < 0) && (GetAsyncKeyState(0x12) >= 0) }
    }

    /// Returns seconds elapsed since the user's last keyboard or mouse input (`GetLastInputInfo`).
    pub fn user_idle_seconds() -> u32 {
        unsafe {
            let mut lii = LASTINPUTINFO {
                cb_size: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dw_time: 0,
            };
            if GetLastInputInfo(&mut lii) != 0 {
                let now = GetTickCount();
                let diff_ms = now.wrapping_sub(lii.dw_time);
                diff_ms / 1000
            } else {
                0
            }
        }
    }

    static DWM_GET_WIN_ATTR: OnceLock<usize> = OnceLock::new();

    unsafe fn extended_window_rect(hwnd: HWND) -> Option<RECT> {
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ptr = *DWM_GET_WIN_ATTR.get_or_init(|| {
            let hmod = LoadLibraryW(to_wide("dwmapi.dll").as_ptr());
            if hmod.is_null() {
                return 0;
            }
            GetProcAddress(hmod, b"DwmGetWindowAttribute\0".as_ptr()) as usize
        });
        if ptr != 0 {
            type FnDwmGetAttr =
                unsafe extern "system" fn(HWND, u32, *mut c_void, u32) -> i32;
            let f: FnDwmGetAttr = std::mem::transmute(ptr);
            if f(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut wr as *mut RECT as *mut c_void,
                std::mem::size_of::<RECT>() as u32,
            ) == 0
            {
                return Some(wr);
            }
        }
        if GetWindowRect(hwnd, &mut wr) != 0 {
            Some(wr)
        } else {
            None
        }
    }

    unsafe fn is_desktop_or_shell_window(hwnd: HWND) -> bool {
        if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return true;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
        if n > 0 {
            let name = String::from_utf16_lossy(&cls[..n as usize]);
            if name.eq_ignore_ascii_case("WorkerW") || name.eq_ignore_ascii_case("Progman") {
                return true;
            }
        }
        false
    }

    unsafe fn is_hwnd_fullscreen_on_rect(hwnd: HWND, wr: RECT, mr: RECT) -> bool {
        let covers_all_edges =
            wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom;
        if !covers_all_edges {
            return false;
        }
        // Distinguish normal/custom-titlebar maximized windows (e.g. under Auto-Hide Taskbar)
        // from true exclusive or borderless fullscreen windows.
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if IsZoomed(hwnd) != 0 && (style & (WS_CAPTION | WS_THICKFRAME)) != 0 {
            return false;
        }
        true
    }

    /// Queries whether a maximized (non-fullscreen) foreground window sits on `mon`.
    /// Returns `None` when the foreground window is the notch itself (`self_hwnd_raw`)
    /// so the caller can preserve the prior `fg_maximized` state instead of collapsing Auto-Peek.
    pub fn query_foreground_maximized_on_monitor(
        self_hwnd_raw: usize,
        mon: &MonitorDesc,
    ) -> Option<bool> {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return Some(false);
            }
            if (fg as usize) == self_hwnd_raw {
                return None;
            }
            if is_desktop_or_shell_window(fg) {
                return Some(false);
            }
            let Some(wr) = extended_window_rect(fg) else {
                return Some(false);
            };
            let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if hmon.is_null() {
                return Some(false);
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut mi) == 0 {
                return Some(false);
            }
            // Must be on the same monitor as the notch
            if mi.rc_monitor.left != mon.left || mi.rc_monitor.top != mon.top {
                return Some(false);
            }
            // Exclude true fullscreen apps (handled by hide_fullscreen)
            if is_hwnd_fullscreen_on_rect(fg, wr, mi.rc_monitor) {
                return Some(false);
            }
            if IsZoomed(fg) != 0 {
                return Some(true);
            }
            // Also match borderless maximized windows (e.g., Electron/browsers filling rc_work)
            let rw = mi.rc_work;
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            let ww = rw.right - rw.left;
            let wh = rw.bottom - rw.top;
            Some(w >= ww - 16 && h >= wh - 16 && wr.top <= rw.top + 8)
        }
    }

    /// True when a maximized (non-fullscreen) foreground window sits on the notch's monitor `mon`.
    pub fn is_foreground_maximized_on_monitor(self_hwnd_raw: usize, mon: &MonitorDesc) -> bool {
        query_foreground_maximized_on_monitor(self_hwnd_raw, mon).unwrap_or(false)
    }

    pub fn current_input_language() -> String {
        unsafe {
            let fg = GetForegroundWindow();
            let tid = if !fg.is_null() {
                GetWindowThreadProcessId(fg, null_mut())
            } else {
                0
            };
            let hkl = GetKeyboardLayout(tid) as usize;
            let primary_lang = (hkl & 0x3FF) as u16;
            match primary_lang {
                0x09 => "EN",
                0x21 => "ID",
                0x01 => "AR",
                0x11 => "JA",
                0x04 => "ZH",
                0x12 => "KO",
                0x0C => "FR",
                0x07 => "DE",
                0x0A => "ES",
                0x19 => "RU",
                0x16 => "PT",
                0x10 => "IT",
                0x13 => "NL",
                0x1F => "TR",
                0x2A => "VI",
                0x1E => "TH",
                0x3E => "MS",
                _ => "EN",
            }
            .to_string()
        }
    }

    pub fn is_fullscreen_app_active_on_monitor(self_hwnd_raw: usize, mon: &MonitorDesc) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || (fg as usize) == self_hwnd_raw {
                return false;
            }
            if is_desktop_or_shell_window(fg) {
                return false;
            }
            let Some(wr) = extended_window_rect(fg) else {
                return false;
            };
            let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if hmon.is_null() {
                return false;
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut mi) == 0 {
                return false;
            }
            if mi.rc_monitor.left != mon.left
                || mi.rc_monitor.top != mon.top
                || mi.rc_monitor.right != mon.right
                || mi.rc_monitor.bottom != mon.bottom
            {
                return false;
            }
            is_hwnd_fullscreen_on_rect(fg, wr, mi.rc_monitor)
        }
    }

    pub fn is_fullscreen_app_active(self_hwnd_raw: usize) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || (fg as usize) == self_hwnd_raw {
                return false;
            }
            if is_desktop_or_shell_window(fg) {
                return false;
            }
            let Some(wr) = extended_window_rect(fg) else {
                return false;
            };
            let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if hmon.is_null() {
                return false;
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut mi) == 0 {
                return false;
            }
            is_hwnd_fullscreen_on_rect(fg, wr, mi.rc_monitor)
        }
    }

    /// Returns the Win32 clipboard sequence counter so callers can skip `OpenClipboard`
    /// completely unless clipboard contents actually changed.
    pub fn clipboard_sequence_number() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    /// Reads `CF_UNICODETEXT` from an ALREADY-OPEN clipboard, strictly bounded by `GlobalSize`.
    unsafe fn read_clipboard_unicode_locked() -> Option<String> {
        let h = GetClipboardData(CF_UNICODETEXT);
        if h.is_null() {
            return None;
        }
        let byte_size = GlobalSize(h);
        if byte_size < 2 {
            return None;
        }
        let max_u16 = (byte_size / 2).min(200_000);
        let ptr = GlobalLock(h) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while len < max_u16 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let out = String::from_utf16_lossy(slice);
        GlobalUnlock(h);
        Some(out)
    }

    /// Unfiltered explicit clipboard read for user-initiated `Ctrl+V` (allows pasting secrets
    /// copied from password managers while remaining strictly `GlobalSize`-bounded).
    pub fn clipboard_get_text_direct() -> Option<String> {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let out = if IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 {
                read_clipboard_unicode_locked()
            } else {
                None
            };
            CloseClipboard();
            out
        }
    }

    /// Reads clipboard text for background history monitoring while respecting Windows clipboard
    /// privacy guards (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`,
    /// and `CanIncludeInClipboardHistory == 0`). Opens clipboard first to prevent TOCTOU races.
    pub fn clipboard_get_text() -> Option<String> {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let out = (|| -> Option<String> {
                if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                    return None;
                }
                for name in [
                    "ExcludeClipboardContentFromMonitorProcessing",
                    "Clipboard Viewer Ignore",
                ] {
                    let fmt = RegisterClipboardFormatW(to_wide(name).as_ptr());
                    if fmt != 0 && IsClipboardFormatAvailable(fmt) != 0 {
                        return None;
                    }
                }
                let can_inc_fmt =
                    RegisterClipboardFormatW(to_wide("CanIncludeInClipboardHistory").as_ptr());
                if can_inc_fmt != 0 && IsClipboardFormatAvailable(can_inc_fmt) != 0 {
                    let hc = GetClipboardData(can_inc_fmt);
                    if !hc.is_null() {
                        if GlobalSize(hc) < std::mem::size_of::<i32>() {
                            return None;
                        }
                        let p = GlobalLock(hc) as *const i32;
                        if !p.is_null() {
                            let allowed = *p != 0;
                            GlobalUnlock(hc);
                            if !allowed {
                                return None;
                            }
                        } else {
                            return None;
                        }
                    }
                }
                read_clipboard_unicode_locked()
            })();
            CloseClipboard();
            out
        }
    }

    pub fn clipboard_set_text(text: &str) {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return;
            }
            EmptyClipboard();
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = wide.len() * 2;
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if !h.is_null() {
                let dst = GlobalLock(h) as *mut u16;
                if !dst.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                    GlobalUnlock(h);
                    if SetClipboardData(CF_UNICODETEXT, h).is_null() {
                        GlobalFree(h);
                    }
                } else {
                    GlobalFree(h);
                }
            }
            CloseClipboard();
        }
    }

    /// Places one or more existing file paths onto the Windows clipboard as `CF_HDROP`
    /// so `Ctrl+V` pastes the actual file attachments in WhatsApp, Discord, Telegram, Explorer, or email.
    pub fn clipboard_set_files(paths: &[PathBuf]) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let mut wide: Vec<u16> = Vec::new();
        let mut any = false;
        for p in paths {
            if p.exists() {
                wide.extend(p.as_os_str().encode_wide());
                wide.push(0);
                any = true;
            }
        }
        if !any {
            return false;
        }
        wide.push(0); // double-null terminator required by DROPFILES

        let header_size = std::mem::size_of::<DROPFILES>();
        let total_bytes = header_size + wide.len() * 2;
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes);
            if h.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(h) as *mut u8;
            if ptr.is_null() {
                GlobalFree(h);
                CloseClipboard();
                return false;
            }
            let df = DROPFILES {
                p_files: header_size as u32,
                pt: POINT { x: 0, y: 0 },
                f_nc: 0,
                f_wide: 1,
            };
            std::ptr::write(ptr as *mut DROPFILES, df);
            std::ptr::copy_nonoverlapping(
                wide.as_ptr(),
                ptr.add(header_size) as *mut u16,
                wide.len(),
            );
            GlobalUnlock(h);
            let ok = !SetClipboardData(CF_HDROP, h).is_null();
            if !ok {
                GlobalFree(h);
            }
            CloseClipboard();
            ok
        }
    }

    struct WlanApi {
        open: usize,
        enum_if: usize,
        query: usize,
        free_mem: usize,
        close: usize,
    }

    struct Dxva2Api {
        num: usize,
        get: usize,
        bri: usize,
        des: usize,
    }

    static WLAN_API: OnceLock<Option<WlanApi>> = OnceLock::new();
    static DXVA2_API: OnceLock<Option<Dxva2Api>> = OnceLock::new();

    /// Blocking Wi-Fi SSID query using cached `wlanapi.dll` function pointers (called only off UI thread).
    fn query_wifi_ssid_blocking() -> Option<String> {
        #[repr(C)]
        struct WlanInterfaceInfo {
            guid: GUID,
            desc: [u16; 256],
            state: u32,
        }
        #[repr(C)]
        struct WlanInterfaceInfoList {
            dw_number_of_items: u32,
            dw_index: u32,
            interface_info: [WlanInterfaceInfo; 1],
        }
        #[repr(C)]
        struct Dot11Ssid {
            u_ssid_length: u32,
            uc_ssid: [u8; 32],
        }
        #[repr(C)]
        struct WlanAssociationAttrs {
            dot11_ssid: Dot11Ssid,
        }
        #[repr(C)]
        struct WlanConnectionAttrs {
            is_state: u32,
            wlan_connection_mode: u32,
            str_profile_name: [u16; 256],
            wlan_association_attributes: WlanAssociationAttrs,
        }

        unsafe {
            let api = WLAN_API
                .get_or_init(|| {
                    let h_wlan = LoadLibraryW(to_wide("wlanapi.dll").as_ptr());
                    if h_wlan.is_null() {
                        return None;
                    }
                    let open = GetProcAddress(h_wlan, b"WlanOpenHandle\0".as_ptr()) as usize;
                    let enum_if = GetProcAddress(h_wlan, b"WlanEnumInterfaces\0".as_ptr()) as usize;
                    let query = GetProcAddress(h_wlan, b"WlanQueryInterface\0".as_ptr()) as usize;
                    let free_mem = GetProcAddress(h_wlan, b"WlanFreeMemory\0".as_ptr()) as usize;
                    let close = GetProcAddress(h_wlan, b"WlanCloseHandle\0".as_ptr()) as usize;
                    if open == 0 || enum_if == 0 || query == 0 || free_mem == 0 || close == 0 {
                        return None;
                    }
                    Some(WlanApi {
                        open,
                        enum_if,
                        query,
                        free_mem,
                        close,
                    })
                })
                .as_ref()?;

            type FnOpen = unsafe extern "system" fn(u32, *mut c_void, *mut u32, *mut HANDLE) -> u32;
            type FnEnum =
                unsafe extern "system" fn(HANDLE, *mut c_void, *mut *mut WlanInterfaceInfoList) -> u32;
            type FnQuery = unsafe extern "system" fn(
                HANDLE,
                *const GUID,
                u32,
                *mut c_void,
                *mut u32,
                *mut *mut c_void,
                *mut u32,
            ) -> u32;
            type FnFree = unsafe extern "system" fn(*mut c_void);
            type FnClose = unsafe extern "system" fn(HANDLE, *mut c_void) -> u32;

            let open: FnOpen = std::mem::transmute(api.open);
            let enum_if: FnEnum = std::mem::transmute(api.enum_if);
            let query: FnQuery = std::mem::transmute(api.query);
            let free_mem: FnFree = std::mem::transmute(api.free_mem);
            let close: FnClose = std::mem::transmute(api.close);

            let mut neg_ver = 0u32;
            let mut client: HANDLE = null_mut();
            if open(2, null_mut(), &mut neg_ver, &mut client) != 0 || client.is_null() {
                return None;
            }
            let mut list_ptr: *mut WlanInterfaceInfoList = null_mut();
            let mut found: Option<String> = None;
            if enum_if(client, null_mut(), &mut list_ptr) == 0 && !list_ptr.is_null() {
                let count = (*list_ptr).dw_number_of_items as usize;
                let base = (*list_ptr).interface_info.as_ptr();
                for i in 0..count.min(16) {
                    let info = &*base.add(i);
                    if info.state == 1 {
                        // wlan_interface_state_connected = 1, opcode 7 = current_connection
                        let mut data_size = 0u32;
                        let mut data_ptr: *mut c_void = null_mut();
                        let mut val_type = 0u32;
                        if query(
                            client,
                            &info.guid,
                            7,
                            null_mut(),
                            &mut data_size,
                            &mut data_ptr,
                            &mut val_type,
                        ) == 0
                            && !data_ptr.is_null()
                            && (data_size as usize) >= std::mem::size_of::<WlanConnectionAttrs>()
                        {
                            let attrs = &*(data_ptr as *const WlanConnectionAttrs);
                            let len = (attrs
                                .wlan_association_attributes
                                .dot11_ssid
                                .u_ssid_length as usize)
                                .min(32);
                            if len > 0 {
                                let ssid = String::from_utf8_lossy(
                                    &attrs.wlan_association_attributes.dot11_ssid.uc_ssid[..len],
                                )
                                .trim()
                                .to_string();
                                if !ssid.is_empty() {
                                    found = Some(ssid);
                                }
                            }
                            free_mem(data_ptr);
                            if found.is_some() {
                                break;
                            }
                        }
                    }
                }
                free_mem(list_ptr as *mut c_void);
            }
            close(client, null_mut());
            found
        }
    }

    /// Blocking DDC/CI display brightness query using cached `dxva2.dll` pointers (called only off UI thread).
    fn query_display_brightness_blocking() -> Option<u32> {
        #[repr(C)]
        struct PhysicalMonitor {
            h_physical_monitor: HANDLE,
            sz_description: [u16; 128],
        }
        unsafe {
            let api = DXVA2_API
                .get_or_init(|| {
                    let h_dxva = LoadLibraryW(to_wide("dxva2.dll").as_ptr());
                    if h_dxva.is_null() {
                        return None;
                    }
                    let num = GetProcAddress(
                        h_dxva,
                        b"GetNumberOfPhysicalMonitorsFromHMONITOR\0".as_ptr(),
                    ) as usize;
                    let get = GetProcAddress(
                        h_dxva,
                        b"GetPhysicalMonitorsFromHMONITOR\0".as_ptr(),
                    ) as usize;
                    let bri = GetProcAddress(h_dxva, b"GetMonitorBrightness\0".as_ptr()) as usize;
                    let des =
                        GetProcAddress(h_dxva, b"DestroyPhysicalMonitors\0".as_ptr()) as usize;
                    if num == 0 || get == 0 || bri == 0 || des == 0 {
                        return None;
                    }
                    Some(Dxva2Api { num, get, bri, des })
                })
                .as_ref()?;

            type FnNum = unsafe extern "system" fn(HMONITOR, *mut u32) -> i32;
            type FnGet = unsafe extern "system" fn(HMONITOR, u32, *mut PhysicalMonitor) -> i32;
            type FnBri = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> i32;
            type FnDes = unsafe extern "system" fn(u32, *mut PhysicalMonitor) -> i32;

            let f_num: FnNum = std::mem::transmute(api.num);
            let f_get: FnGet = std::mem::transmute(api.get);
            let f_bri: FnBri = std::mem::transmute(api.bri);
            let f_des: FnDes = std::mem::transmute(api.des);

            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            if hmon.is_null() {
                return None;
            }
            let mut count = 0u32;
            if f_num(hmon, &mut count) == 0 || count == 0 {
                return None;
            }
            let n = count.min(4) as usize;
            let mut mons: Vec<PhysicalMonitor> = (0..n).map(|_| std::mem::zeroed()).collect();
            let mut result = None;
            if f_get(hmon, n as u32, mons.as_mut_ptr()) != 0 {
                let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
                if f_bri(mons[0].h_physical_monitor, &mut min_b, &mut cur_b, &mut max_b) != 0
                    && max_b > min_b
                {
                    let pct = ((cur_b.saturating_sub(min_b) as f32 / (max_b - min_b) as f32)
                        * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u32;
                    result = Some(pct);
                }
                f_des(n as u32, mons.as_mut_ptr());
            }
            result
        }
    }

    // ---- Background Hardware Sensor Worker (DDC/CI brightness + WLAN SSID off UI thread) ----
    enum HwCmd {
        Wake,
        Shutdown,
    }

    static HW_WIFI_CACHED: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();
    static HW_BRI_CACHED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    static HW_WIFI_WANTED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static HW_BRI_WANTED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static HW_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static HW_CMD_TX: OnceLock<Sender<HwCmd>> = OnceLock::new();

    fn start_hw_sensor_worker() {
        let _ = HW_WIFI_CACHED.get_or_init(|| std::sync::Mutex::new(None));
        let _ = HW_CMD_TX.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<HwCmd>();
            let _ = std::thread::Builder::new()
                .name("hw-sensors".into())
                .stack_size(192 * 1024)
                .spawn(move || {
                    // Warm initial snapshots asynchronously so early UI ticks never block or false-trigger
                    let init_ssid = query_wifi_ssid_blocking();
                    if let Some(lock) = HW_WIFI_CACHED.get() {
                        if let Ok(mut g) = lock.lock() {
                            *g = init_ssid;
                        }
                    }
                    let init_bri = query_display_brightness_blocking()
                        .map(|v| v as i32)
                        .unwrap_or(-1);
                    HW_BRI_CACHED.store(init_bri, std::sync::atomic::Ordering::Relaxed);

                    loop {
                        let hidden = HW_HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
                        let wait_ms = if hidden { 5000 } else { 2000 };
                        match rx.recv_timeout(std::time::Duration::from_millis(wait_ms)) {
                            Ok(HwCmd::Shutdown)
                            | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            Ok(HwCmd::Wake) => {
                                let mut stop = false;
                                while let Ok(cmd) = rx.try_recv() {
                                    if matches!(cmd, HwCmd::Shutdown) {
                                        stop = true;
                                        break;
                                    }
                                }
                                if stop {
                                    break;
                                }
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        if HW_HIDDEN.load(std::sync::atomic::Ordering::Relaxed) {
                            continue;
                        }
                        if HW_BRI_WANTED.swap(false, std::sync::atomic::Ordering::Relaxed) {
                            let val = query_display_brightness_blocking()
                                .map(|v| v as i32)
                                .unwrap_or(-1);
                            HW_BRI_CACHED.store(val, std::sync::atomic::Ordering::Relaxed);
                        }
                        if HW_WIFI_WANTED.swap(false, std::sync::atomic::Ordering::Relaxed) {
                            let ssid = query_wifi_ssid_blocking();
                            if let Some(lock) = HW_WIFI_CACHED.get() {
                                if let Ok(mut g) = lock.lock() {
                                    *g = ssid;
                                }
                            }
                        }
                    }
                });
            tx
        });
    }

    /// Non-blocking read of the currently connected Wi-Fi SSID (polled asynchronously off UI thread).
    pub fn read_wifi_ssid() -> Option<String> {
        start_hw_sensor_worker();
        HW_WIFI_WANTED.store(true, std::sync::atomic::Ordering::Relaxed);
        HW_WIFI_CACHED
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|g| g.clone())
    }

    /// Non-blocking read of primary display brightness (`0..=100`, polled asynchronously off UI thread).
    pub fn read_display_brightness() -> Option<u32> {
        start_hw_sensor_worker();
        HW_BRI_WANTED.store(true, std::sync::atomic::Ordering::Relaxed);
        let v = HW_BRI_CACHED.load(std::sync::atomic::Ordering::Relaxed);
        if v >= 0 {
            Some(v as u32)
        } else {
            None
        }
    }

    // ---- Lightweight PC Telemetry (GetSystemTimes + GlobalMemoryStatusEx + GetTickCount64) ----
    static PREV_IDLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static PREV_KERN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static PREV_USER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    pub fn read_pc_telemetry() -> PcTelemetry {
        use std::sync::atomic::Ordering;
        let mut out = PcTelemetry::default();
        unsafe {
            let (mut idle, mut kern, mut user) = (0u64, 0u64, 0u64);
            if GetSystemTimes(&mut idle, &mut kern, &mut user) != 0 {
                let pi = PREV_IDLE.swap(idle, Ordering::Relaxed);
                let pk = PREV_KERN.swap(kern, Ordering::Relaxed);
                let pu = PREV_USER.swap(user, Ordering::Relaxed);
                if pk != 0 || pu != 0 {
                    let di = idle.saturating_sub(pi);
                    let dk = kern.saturating_sub(pk);
                    let du = user.saturating_sub(pu);
                    let total = dk.saturating_add(du);
                    if total > 0 {
                        let busy = total.saturating_sub(di);
                        out.cpu_percent = ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                    }
                }
            }
            let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
            mem.dw_length = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut mem) != 0 && mem.ull_total_phys > 0 {
                out.ram_percent = mem.dw_memory_load.min(100) as u8;
                let gb = 1024.0 * 1024.0 * 1024.0;
                out.ram_total_gb = (mem.ull_total_phys as f64 / gb) as f32;
                let used = mem.ull_total_phys.saturating_sub(mem.ull_avail_phys);
                out.ram_used_gb = (used as f64 / gb) as f32;
            }
            out.uptime_mins = GetTickCount64() / 60_000;
        }
        out
    }

    // ---- Native Windows WASAPI Audio Peak Meter, Master Volume, Mute & Endpoint Name ----
    enum WasapiCmd {
        SetVolume(f32),
        SetMute(bool),
        Wake,
        Shutdown,
    }

    static AUDIO_PEAK_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static AUDIO_VOL_BITS: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0x3F2E_147B); // ~0.68f32
    static AUDIO_MUTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static AUDIO_VOL_READY: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static AUDIO_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static AUDIO_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static AUDIO_CMD_TX: OnceLock<Sender<WasapiCmd>> = OnceLock::new();
    static WASAPI_JOIN: OnceLock<std::sync::Mutex<Option<std::thread::JoinHandle<()>>>> =
        OnceLock::new();
    static AUDIO_DEV_NAME: OnceLock<std::sync::Mutex<String>> = OnceLock::new();

    struct ComObj(*mut c_void);
    impl ComObj {
        #[inline]
        unsafe fn vslot(&self, idx: usize) -> *const c_void {
            let vt = *(self.0 as *const *const *const c_void);
            *vt.add(idx)
        }
    }
    impl Drop for ComObj {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;
                    let rel: FnRelease = std::mem::transmute(self.vslot(2));
                    let _ = rel(self.0);
                }
            }
        }
    }

    pub fn set_audio_meter_active(active: bool) {
        AUDIO_ACTIVE.store(active, std::sync::atomic::Ordering::Relaxed);
    }

    /// Signals whether the notch is hidden to tray/fullscreen so background WASAPI & HW workers
    /// back off polling to save CPU/battery and wake promptly when shown again.
    pub fn set_wasapi_hidden(hidden: bool) {
        let prev = AUDIO_HIDDEN.swap(hidden, std::sync::atomic::Ordering::Relaxed);
        HW_HIDDEN.store(hidden, std::sync::atomic::Ordering::Relaxed);
        if prev && !hidden {
            if let Some(tx) = AUDIO_CMD_TX.get() {
                let _ = tx.send(WasapiCmd::Wake);
            }
            if let Some(tx) = HW_CMD_TX.get() {
                let _ = tx.send(HwCmd::Wake);
            }
        }
    }

    /// Cleanly stops the WASAPI COM thread (uninitializing COM) and background HW sensor worker on exit.
    pub fn shutdown_wasapi_bridge() {
        if let Some(tx) = HW_CMD_TX.get() {
            let _ = tx.send(HwCmd::Shutdown);
        }
        if let Some(tx) = AUDIO_CMD_TX.get() {
            let _ = tx.send(WasapiCmd::Shutdown);
        }
        if let Some(lock) = WASAPI_JOIN.get() {
            if let Ok(mut guard) = lock.lock() {
                if let Some(handle) = guard.take() {
                    let _ = handle.join();
                }
            }
        }
    }

    /// Lock-free current WASAPI master output peak (`0.0..=1.0`).
    pub fn read_audio_peak() -> f32 {
        f32::from_bits(AUDIO_PEAK_BITS.load(std::sync::atomic::Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    /// Lock-free current Windows master volume (`0.0..=1.0`).
    pub fn read_master_volume() -> f32 {
        f32::from_bits(AUDIO_VOL_BITS.load(std::sync::atomic::Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    /// Lock-free current Windows master mute state.
    pub fn read_master_muted() -> bool {
        AUDIO_MUTE.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// True once WASAPI has completed at least one live volume & mute poll.
    pub fn is_wasapi_vol_ready() -> bool {
        AUDIO_VOL_READY.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Returns the friendly name of the default audio output endpoint (used for Bluetooth/audio switch HUD).
    pub fn read_audio_device_name() -> String {
        AUDIO_DEV_NAME
            .get_or_init(|| std::sync::Mutex::new(String::new()))
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Adjusts Windows master volume by `delta` (e.g. `+0.04` or `-0.04`) and returns the new level.
    pub fn adjust_master_volume(delta: f32) -> f32 {
        let cur = read_master_volume();
        let next = (cur + delta).clamp(0.0, 1.0);
        AUDIO_VOL_BITS.store(next.to_bits(), std::sync::atomic::Ordering::Relaxed);
        if let Some(tx) = AUDIO_CMD_TX.get() {
            let _ = tx.send(WasapiCmd::SetVolume(next));
        }
        next
    }

    /// Sets Windows master mute state via the WASAPI bridge.
    pub fn set_master_mute(muted: bool) {
        AUDIO_MUTE.store(muted, std::sync::atomic::Ordering::Relaxed);
        if let Some(tx) = AUDIO_CMD_TX.get() {
            let _ = tx.send(WasapiCmd::SetMute(muted));
        }
    }

    /// Starts the ultra-lightweight WASAPI audio meter, volume/mute & endpoint bridge once (<32 KB RAM).
    pub fn start_wasapi_bridge() {
        start_hw_sensor_worker();
        let _ = AUDIO_DEV_NAME.get_or_init(|| std::sync::Mutex::new(String::new()));
        let join_slot = WASAPI_JOIN.get_or_init(|| std::sync::Mutex::new(None));
        let _ = AUDIO_CMD_TX.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<WasapiCmd>();
            let handle = std::thread::Builder::new()
                .name("wasapi-meter".into())
                .stack_size(192 * 1024)
                .spawn(move || unsafe {
                    let ole_name = to_wide("ole32.dll");
                    let h_ole = LoadLibraryW(ole_name.as_ptr());
                    if h_ole.is_null() {
                        return;
                    }
                    let p_init = GetProcAddress(h_ole, b"CoInitializeEx\0".as_ptr());
                    let p_uninit = GetProcAddress(h_ole, b"CoUninitialize\0".as_ptr());
                    let p_create = GetProcAddress(h_ole, b"CoCreateInstance\0".as_ptr());
                    let p_pv_clear = GetProcAddress(h_ole, b"PropVariantClear\0".as_ptr());
                    if p_init.is_null() || p_uninit.is_null() || p_create.is_null() {
                        return;
                    }
                    type FnCoInitEx = unsafe extern "system" fn(*mut c_void, u32) -> i32;
                    type FnCoUninit = unsafe extern "system" fn();
                    type FnCoCreate = unsafe extern "system" fn(
                        *const GUID,
                        *mut c_void,
                        u32,
                        *const GUID,
                        *mut *mut c_void,
                    ) -> i32;
                    type FnPvClear = unsafe extern "system" fn(*mut PROPVARIANT) -> i32;
                    let co_init: FnCoInitEx = std::mem::transmute(p_init);
                    let co_uninit: FnCoUninit = std::mem::transmute(p_uninit);
                    let co_create: FnCoCreate = std::mem::transmute(p_create);
                    let pv_clear: Option<FnPvClear> = if !p_pv_clear.is_null() {
                        Some(std::mem::transmute(p_pv_clear))
                    } else {
                        None
                    };

                    let hr_init = co_init(null_mut(), 0); // COINIT_MULTITHREADED
                    let did_init = hr_init >= 0;

                    let read_friendly_name = |dev: &ComObj| -> Option<String> {
                        // IMMDevice::OpenPropertyStore (slot 4)
                        type FnOpenStore =
                            unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
                        let open_store: FnOpenStore = std::mem::transmute(dev.vslot(4));
                        let mut store_raw: *mut c_void = null_mut();
                        if open_store(dev.0, 0, &mut store_raw) < 0 || store_raw.is_null() {
                            return None;
                        }
                        let store = ComObj(store_raw);
                        // IPropertyStore::GetValue (slot 5)
                        type FnGetVal = unsafe extern "system" fn(
                            *mut c_void,
                            *const PROPERTYKEY,
                            *mut PROPVARIANT,
                        ) -> i32;
                        let get_val: FnGetVal = std::mem::transmute(store.vslot(5));
                        let mut pv: PROPVARIANT = std::mem::zeroed();
                        let mut out = None;
                        if get_val(store.0, &PKEY_DEVICE_FRIENDLY_NAME, &mut pv) >= 0 {
                            // VT_LPWSTR == 31
                            if pv.vt == 31 && pv.data1 != 0 {
                                let ptr = pv.data1 as *const u16;
                                let mut len = 0usize;
                                while len < 160 && *ptr.add(len) != 0 {
                                    len += 1;
                                }
                                if len > 0 {
                                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                                    let clean = s.trim().to_string();
                                    if !clean.is_empty() {
                                        out = Some(clean);
                                    }
                                }
                            }
                            if let Some(f) = pv_clear {
                                let _ = f(&mut pv);
                            }
                        }
                        out
                    };

                    let acquire = || -> (Option<ComObj>, Option<ComObj>, Option<String>) {
                        let mut enum_raw: *mut c_void = null_mut();
                        if co_create(
                            &CLSID_MM_DEVICE_ENUMERATOR,
                            null_mut(),
                            23, // CLSCTX_ALL
                            &IID_IMM_DEVICE_ENUMERATOR,
                            &mut enum_raw,
                        ) < 0
                            || enum_raw.is_null()
                        {
                            return (None, None, None);
                        }
                        let dev_enum = ComObj(enum_raw);
                        // IMMDeviceEnumerator::GetDefaultAudioEndpoint (slot 4)
                        type FnGetDef =
                            unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32;
                        let get_def: FnGetDef = std::mem::transmute(dev_enum.vslot(4));
                        let mut dev_raw: *mut c_void = null_mut();
                        if get_def(dev_enum.0, 0, 1, &mut dev_raw) < 0 || dev_raw.is_null() {
                            return (None, None, None);
                        }
                        let dev = ComObj(dev_raw);
                        let friendly = read_friendly_name(&dev);

                        // IMMDevice::Activate (slot 3)
                        type FnActivate = unsafe extern "system" fn(
                            *mut c_void,
                            *const GUID,
                            u32,
                            *mut c_void,
                            *mut *mut c_void,
                        ) -> i32;
                        let activate: FnActivate = std::mem::transmute(dev.vslot(3));

                        let mut meter_raw: *mut c_void = null_mut();
                        let meter = if activate(
                            dev.0,
                            &IID_IAUDIO_METER_INFORMATION,
                            23,
                            null_mut(),
                            &mut meter_raw,
                        ) >= 0
                            && !meter_raw.is_null()
                        {
                            Some(ComObj(meter_raw))
                        } else {
                            None
                        };

                        let mut vol_raw: *mut c_void = null_mut();
                        let vol = if activate(
                            dev.0,
                            &IID_IAUDIO_ENDPOINT_VOLUME,
                            23,
                            null_mut(),
                            &mut vol_raw,
                        ) >= 0
                            && !vol_raw.is_null()
                        {
                            Some(ComObj(vol_raw))
                        } else {
                            None
                        };
                        (meter, vol, friendly)
                    };

                    let (mut meter, mut ep_vol, dev_name) = acquire();
                    if let Some(name) = dev_name {
                        if let Some(m) = AUDIO_DEV_NAME.get() {
                            if let Ok(mut g) = m.lock() {
                                *g = name;
                            }
                        }
                    }
                    let mut ticks: u32 = 0;
                    let mut last_reacquire = std::time::Instant::now();

                    loop {
                        // Drain any volume/mute/shutdown commands (keeping latest vol/mute)
                        let mut pending_vol: Option<f32> = None;
                        let mut pending_mute: Option<bool> = None;
                        let mut should_shutdown = false;
                        let hidden = AUDIO_HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
                        let active =
                            AUDIO_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) && !hidden;
                        // ~33ms while playing, ~90ms idle visible, ~1000ms backed-off while hidden
                        let wait_ms = if hidden {
                            1000
                        } else if active {
                            33
                        } else {
                            90
                        };
                        let mut consume_cmd = |cmd: WasapiCmd| match cmd {
                            WasapiCmd::SetVolume(v) => pending_vol = Some(v),
                            WasapiCmd::SetMute(m) => pending_mute = Some(m),
                            WasapiCmd::Wake => {}
                            WasapiCmd::Shutdown => should_shutdown = true,
                        };
                        match rx.recv_timeout(std::time::Duration::from_millis(wait_ms)) {
                            Ok(cmd) => {
                                consume_cmd(cmd);
                                while let Ok(cmd2) = rx.try_recv() {
                                    consume_cmd(cmd2);
                                }
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        if should_shutdown {
                            break;
                        }

                        // Refresh default audio endpoint every ~2.8s when visible to catch Bluetooth / output switches
                        let hidden_now = AUDIO_HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
                        if !hidden_now
                            && ((meter.is_none() && ep_vol.is_none() && ticks % 20 == 0)
                                || last_reacquire.elapsed().as_millis() >= 2800)
                        {
                            last_reacquire = std::time::Instant::now();
                            let (m, v, name) = acquire();
                            if m.is_some() || v.is_some() {
                                meter = m;
                                ep_vol = v;
                            }
                            if let Some(n) = name {
                                if let Some(lock) = AUDIO_DEV_NAME.get() {
                                    if let Ok(mut g) = lock.lock() {
                                        *g = n;
                                    }
                                }
                            }
                        }
                        ticks = ticks.wrapping_add(1);

                        if let Some(target_m) = pending_mute {
                            if let Some(ref v) = ep_vol {
                                // Slot 14: IAudioEndpointVolume::SetMute(BOOL, *const GUID)
                                type FnSetMute =
                                    unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> i32;
                                let set_mute: FnSetMute = std::mem::transmute(v.vslot(14));
                                if set_mute(v.0, if target_m { 1 } else { 0 }, null()) < 0 {
                                    ep_vol = None;
                                }
                            }
                        }

                        if let Some(target_v) = pending_vol {
                            if let Some(ref v) = ep_vol {
                                // Slot 7: SetMasterVolumeLevelScalar(f32, *const GUID)
                                type FnSetVol =
                                    unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> i32;
                                let set_vol: FnSetVol = std::mem::transmute(v.vslot(7));
                                if set_vol(v.0, target_v.clamp(0.0, 1.0), null()) < 0 {
                                    ep_vol = None;
                                }
                            }
                        } else if !hidden_now && (!active || ticks % 3 == 0) {
                            // Poll every ~90-100ms when visible for immediate physical keyboard volume/mute HUD response
                            if let Some(ref v) = ep_vol {
                                // Slot 9: GetMasterVolumeLevelScalar(*mut f32)
                                type FnGetVol =
                                    unsafe extern "system" fn(*mut c_void, *mut f32) -> i32;
                                let get_vol: FnGetVol = std::mem::transmute(v.vslot(9));
                                let mut lvl = 0.0f32;
                                if get_vol(v.0, &mut lvl) >= 0 && lvl.is_finite() {
                                    AUDIO_VOL_BITS.store(
                                        lvl.clamp(0.0, 1.0).to_bits(),
                                        std::sync::atomic::Ordering::Relaxed,
                                    );
                                    // Slot 15: GetMute(*mut i32)
                                    type FnGetMute =
                                        unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
                                    let get_mute: FnGetMute = std::mem::transmute(v.vslot(15));
                                    let mut muted: i32 = 0;
                                    if get_mute(v.0, &mut muted) >= 0 {
                                        AUDIO_MUTE.store(
                                            muted != 0,
                                            std::sync::atomic::Ordering::Relaxed,
                                        );
                                    }
                                    AUDIO_VOL_READY
                                        .store(true, std::sync::atomic::Ordering::Relaxed);
                                } else {
                                    ep_vol = None;
                                }
                            }
                        }

                        if active && !hidden_now {
                            if let Some(ref m) = meter {
                                // Slot 3: IAudioMeterInformation::GetPeakValue(*mut f32)
                                type FnGetPeak =
                                    unsafe extern "system" fn(*mut c_void, *mut f32) -> i32;
                                let get_peak: FnGetPeak = std::mem::transmute(m.vslot(3));
                                let mut peak = 0.0f32;
                                if get_peak(m.0, &mut peak) >= 0 && peak.is_finite() {
                                    AUDIO_PEAK_BITS.store(
                                        peak.clamp(0.0, 1.0).to_bits(),
                                        std::sync::atomic::Ordering::Relaxed,
                                    );
                                } else {
                                    meter = None;
                                    AUDIO_PEAK_BITS.store(0, std::sync::atomic::Ordering::Relaxed);
                                }
                            }
                        } else {
                            AUDIO_PEAK_BITS.store(0, std::sync::atomic::Ordering::Relaxed);
                        }
                    }

                    drop(meter);
                    drop(ep_vol);
                    if did_init {
                        co_uninit();
                    }
                });
            if let Ok(h) = handle {
                if let Ok(mut guard) = join_slot.lock() {
                    *guard = Some(h);
                }
            }
            tx
        });
    }

    static OCR_HIDE_SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static OCR_HIDE_ACK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// Called on the notch UI thread after handling `WM_OCR_VISIBILITY` hide (`wParam = 1`)
    /// so the OCR worker knows the notch is hidden before capturing the desktop.
    pub fn ack_ocr_hide(seq: u32) {
        OCR_HIDE_ACK.store(seq, std::sync::atomic::Ordering::Release);
    }

    /// Posts `WM_OCR_VISIBILITY(0, 0)` to restore the notch window on the UI thread.
    pub fn post_ocr_restore(notch_hwnd_raw: usize) {
        if notch_hwnd_raw != 0 {
            unsafe {
                PostMessageW(notch_hwnd_raw as HWND, WM_OCR_VISIBILITY, 0, 0);
            }
        }
    }

    struct OcrRestoreGuard(usize);
    impl Drop for OcrRestoreGuard {
        fn drop(&mut self) {
            post_ocr_restore(self.0);
        }
    }

    // ---- Native Fullscreen Region-Snip Overlay for Smart OCR (Ctrl+Alt+T) ----
    struct SnipOverlay {
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        clean_bgra: Vec<u32>,
        dim_bgra: Vec<u32>,
        mem_dc: HDC,
        bmp: HANDLE,
        old_obj: HANDLE,
        bits: *mut u32,
        dragging: bool,
        start_x: i32,
        start_y: i32,
        cur_x: i32,
        cur_y: i32,
        result_rect: Option<(i32, i32, i32, i32)>,
        done: bool,
    }

    thread_local! {
        static SNIP_STATE: std::cell::RefCell<Option<SnipOverlay>> = const { std::cell::RefCell::new(None) };
    }

    /// Paints the overlay DIB inside a brief `try_borrow_mut`, then drops the RefCell borrow
    /// BEFORE invoking `UpdateLayeredWindow` so re-entrant Win32 messages can never abort.
    unsafe fn repaint_snip_overlay(hwnd: HWND) {
        let present_info = SNIP_STATE.with(|c| {
            let Ok(mut guard) = c.try_borrow_mut() else {
                return None;
            };
            let st = guard.as_mut()?;
            if st.mem_dc.is_null() || st.bits.is_null() || st.vw <= 0 || st.vh <= 0 {
                return None;
            }
            let w = st.vw as usize;
            let h = st.vh as usize;
            let out = std::slice::from_raw_parts_mut(st.bits, w * h);
            out.copy_from_slice(&st.dim_bgra);

            if st.dragging {
                let x0 = st.start_x.min(st.cur_x).clamp(0, st.vw - 1) as usize;
                let x1 = st.start_x.max(st.cur_x).clamp(0, st.vw - 1) as usize;
                let y0 = st.start_y.min(st.cur_y).clamp(0, st.vh - 1) as usize;
                let y1 = st.start_y.max(st.cur_y).clamp(0, st.vh - 1) as usize;
                if x1 > x0 + 1 && y1 > y0 + 1 {
                    // Reveal crisp undimmed screen inside the selection box
                    for y in y0..=y1 {
                        let row = y * w;
                        out[row + x0..=row + x1]
                            .copy_from_slice(&st.clean_bgra[row + x0..=row + x1]);
                    }
                    // Crisp 2px electric-blue border around selected region
                    let border_bgra: u32 =
                        (0xFFu32 << 24) | (72u32 << 16) | (168u32 << 8) | 255u32;
                    for t in 0..2usize {
                        let yt = (y0 + t).min(y1);
                        let yb = y1.saturating_sub(t).max(y0);
                        for x in x0..=x1 {
                            out[yt * w + x] = border_bgra;
                            out[yb * w + x] = border_bgra;
                        }
                        let xl = (x0 + t).min(x1);
                        let xr = x1.saturating_sub(t).max(x0);
                        for y in y0..=y1 {
                            out[y * w + xl] = border_bgra;
                            out[y * w + xr] = border_bgra;
                        }
                    }
                }
            }
            GdiFlush();
            Some((st.vx, st.vy, st.vw, st.vh, st.mem_dc))
        });

        if let Some((vx, vy, vw, vh, mem_dc)) = present_info {
            let screen_dc = GetDC(null_mut());
            let pt_dst = POINT { x: vx, y: vy };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE { cx: vw, cy: vh };
            let blend = BLENDFUNCTION {
                blend_op: AC_SRC_OVER,
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &pt_dst,
                &size,
                mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(null_mut(), screen_dc);
        }
    }

    unsafe extern "system" fn snip_wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match msg {
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                return 1;
            }
            WM_CLOSE => {
                SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.result_rect = None;
                            st.done = true;
                        }
                    }
                });
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.done = true;
                        }
                    }
                });
                PostQuitMessage(0);
                return 0;
            }
            WM_KEYDOWN => {
                if w_param == VK_ESCAPE {
                    SNIP_STATE.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.result_rect = None;
                                st.done = true;
                            }
                        }
                    });
                    PostQuitMessage(0);
                    return 0;
                }
            }
            WM_RBUTTONDOWN => {
                SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.result_rect = None;
                            st.done = true;
                        }
                    }
                });
                PostQuitMessage(0);
                return 0;
            }
            WM_LBUTTONDOWN => {
                let x = (l_param & 0xFFFF) as i16 as i32;
                let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                let started = SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dragging = true;
                            st.start_x = x;
                            st.start_y = y;
                            st.cur_x = x;
                            st.cur_y = y;
                            return true;
                        }
                    }
                    false
                });
                if started {
                    SetCapture(hwnd);
                    repaint_snip_overlay(hwnd);
                }
                return 0;
            }
            WM_MOUSEMOVE => {
                let x = (l_param & 0xFFFF) as i16 as i32;
                let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                let need_repaint = SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.dragging {
                                st.cur_x = x;
                                st.cur_y = y;
                                return true;
                            }
                        }
                    }
                    false
                });
                if need_repaint {
                    repaint_snip_overlay(hwnd);
                }
                return 0;
            }
            WM_LBUTTONUP => {
                let x = (l_param & 0xFFFF) as i16 as i32;
                let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                let finished_drag = SNIP_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.dragging {
                                st.dragging = false;
                                let x0 = st.start_x.min(x).clamp(0, st.vw);
                                let x1 = st.start_x.max(x).clamp(0, st.vw);
                                let y0 = st.start_y.min(y).clamp(0, st.vh);
                                let y1 = st.start_y.max(y).clamp(0, st.vh);
                                if x1 - x0 >= 8 && y1 - y0 >= 8 {
                                    st.result_rect = Some((x0, y0, x1 - x0, y1 - y0));
                                }
                                st.done = true;
                                return true;
                            }
                        }
                    }
                    false
                });
                if finished_drag {
                    ReleaseCapture();
                    PostQuitMessage(0);
                }
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w_param, l_param)
    }

    /// Runs interactive fullscreen region snip on the calling worker thread, returning
    /// `(width, height, rgba_pixels)` of ONLY the selected rectangle, or `None` if cancelled.
    pub fn interactive_snip_region(notch_hwnd_raw: usize) -> Option<(u32, u32, Vec<u8>)> {
        unsafe {
            let notch_hwnd = notch_hwnd_raw as HWND;
            let _restore_guard = if !notch_hwnd.is_null() {
                let seq = OCR_HIDE_SEQ
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                    .wrapping_add(1);
                PostMessageW(notch_hwnd, WM_OCR_VISIBILITY, 1, seq as isize);
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                while OCR_HIDE_ACK.load(std::sync::atomic::Ordering::Acquire) != seq
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                // Let DWM composite one frame cleanly without the notch before BitBlt
                std::thread::sleep(std::time::Duration::from_millis(35));
                Some(OcrRestoreGuard(notch_hwnd_raw))
            } else {
                None
            };

            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let mut vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let mut vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if vw <= 0 || vh <= 0 {
                vw = GetSystemMetrics(SM_CXSCREEN).max(800);
                vh = GetSystemMetrics(SM_CYSCREEN).max(600);
            }

            // Capture clean virtual desktop pixels via GDI BitBlt
            let screen_dc = GetDC(null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmi_header: BITMAPINFOHEADER {
                    bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: vw,
                    bi_height: -vh,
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
            let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }
            let old_obj = SelectObject(mem_dc, bmp);
            BitBlt(mem_dc, 0, 0, vw, vh, screen_dc, vx, vy, SRCCOPY);
            GdiFlush();
            ReleaseDC(null_mut(), screen_dc);

            let count = (vw as usize) * (vh as usize);
            let src_slice = std::slice::from_raw_parts(bits as *const u32, count);
            let mut clean_bgra = Vec::with_capacity(count);
            let mut dim_bgra = Vec::with_capacity(count);
            for &px in src_slice {
                let b = (px & 0xFF) as u32;
                let g = ((px >> 8) & 0xFF) as u32;
                let r = ((px >> 16) & 0xFF) as u32;
                clean_bgra.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
                // 35% darkened backdrop (multiply by 0.65)
                let db = (b * 166) >> 8;
                let dg = (g * 166) >> 8;
                let dr = (r * 166) >> 8;
                dim_bgra.push(0xFF00_0000 | (dr << 16) | (dg << 8) | db);
            }

            let hinst = GetModuleHandleW(null());
            let cls = to_wide("SakuBarOcrSnipOverlay");
            let wc = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: snip_wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: null_mut(),
                h_cursor: LoadCursorW(null_mut(), IDC_CROSS),
                hbr_background: null_mut(),
                lpsz_menu_name: null(),
                lpsz_class_name: cls.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                cls.as_ptr(),
                cls.as_ptr(),
                WS_POPUP,
                vx,
                vy,
                vw,
                vh,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            );
            if hwnd.is_null() {
                SelectObject(mem_dc, old_obj);
                DeleteObject(bmp);
                DeleteDC(mem_dc);
                return None;
            }

            SNIP_STATE.with(|c| {
                *c.borrow_mut() = Some(SnipOverlay {
                    vx,
                    vy,
                    vw,
                    vh,
                    clean_bgra,
                    dim_bgra,
                    mem_dc,
                    bmp,
                    old_obj,
                    bits: bits as *mut u32,
                    dragging: false,
                    start_x: 0,
                    start_y: 0,
                    cur_x: 0,
                    cur_y: 0,
                    result_rect: None,
                    done: false,
                });
            });

            repaint_snip_overlay(hwnd);
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(hwnd);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                let finished = SNIP_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|b| b.as_ref().map(|s| s.done))
                        .unwrap_or(true)
                });
                if finished {
                    break;
                }
            }

            if IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }

            let cropped = SNIP_STATE.with(|c| {
                let mut guard = c.borrow_mut();
                let st = guard.take()?;
                let out = st.result_rect.map(|(rx, ry, rw, rh)| {
                    let mut rgba = Vec::with_capacity((rw as usize) * (rh as usize) * 4);
                    let stride = st.vw as usize;
                    for y in 0..(rh as usize) {
                        let row = (ry as usize + y) * stride;
                        for x in 0..(rw as usize) {
                            let px = st.clean_bgra[row + rx as usize + x];
                            let b = (px & 0xFF) as u8;
                            let g = ((px >> 8) & 0xFF) as u8;
                            let r = ((px >> 16) & 0xFF) as u8;
                            rgba.push(r);
                            rgba.push(g);
                            rgba.push(b);
                            rgba.push(255);
                        }
                    }
                    (rw as u32, rh as u32, rgba)
                });
                SelectObject(st.mem_dc, st.old_obj);
                DeleteObject(st.bmp);
                DeleteDC(st.mem_dc);
                out
            });

            cropped
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win {
    use super::*;
    static TMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub fn init_process_job() {}
    pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let seq = TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(format!(".{}.{}.tmp", std::process::id(), seq));
        let tmp = PathBuf::from(tmp_os);
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)
    }
    pub fn dpapi_protect(plain: &[u8]) -> Option<Vec<u8>> {
        Some(plain.to_vec())
    }
    pub fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
        Some(cipher.to_vec())
    }
    pub fn pick_file_dialog_owned(_owner_hwnd: usize) -> Option<PathBuf> {
        None
    }
    pub fn pick_file_dialog() -> Option<PathBuf> {
        pick_file_dialog_owned(0)
    }
    pub fn primary_screen_width() -> f32 {
        1440.0
    }
    pub fn trim_memory() {}
    pub fn enumerate_monitors() -> Vec<MonitorDesc> {
        vec![MonitorDesc {
            index: 0,
            label: "Main screen (1440x900)".to_string(),
            left: 0,
            top: 0,
            right: 1440,
            bottom: 900,
            work_left: 0,
            work_top: 0,
            work_right: 1440,
            work_bottom: 860,
            dpi_scale: 1.0,
            is_primary: true,
        }]
    }
    pub fn get_startup_enabled() -> bool {
        false
    }
    pub fn set_startup_enabled(_enable: bool) -> bool {
        false
    }
    pub fn send_media_key(_action: MediaAction) {}
    pub fn play_chime() {}
    pub fn open_url(_url: &str) {}
    pub fn open_path(_path: &str) {}
    pub fn reveal_in_explorer(_path: &str) {}
    pub fn is_ctrl_only_held() -> bool {
        false
    }
    pub fn user_idle_seconds() -> u32 {
        0
    }
    pub fn query_foreground_maximized_on_monitor(
        _self_hwnd_raw: usize,
        _mon: &MonitorDesc,
    ) -> Option<bool> {
        Some(false)
    }
    pub fn is_foreground_maximized_on_monitor(_self_hwnd_raw: usize, _mon: &MonitorDesc) -> bool {
        false
    }
    pub fn current_input_language() -> String {
        "EN".to_string()
    }
    pub fn is_fullscreen_app_active_on_monitor(_self_hwnd_raw: usize, _mon: &MonitorDesc) -> bool {
        false
    }
    pub fn is_fullscreen_app_active(_self_hwnd_raw: usize) -> bool {
        false
    }
    pub fn clipboard_sequence_number() -> u32 {
        0
    }
    pub fn clipboard_get_text_direct() -> Option<String> {
        None
    }
    pub fn clipboard_get_text() -> Option<String> {
        None
    }
    pub fn clipboard_set_text(_text: &str) {}
    pub fn clipboard_set_files(_paths: &[PathBuf]) -> bool {
        false
    }
    pub fn read_wifi_ssid() -> Option<String> {
        None
    }
    pub fn read_display_brightness() -> Option<u32> {
        None
    }
    pub fn read_pc_telemetry() -> PcTelemetry {
        PcTelemetry {
            cpu_percent: 18.0,
            ram_percent: 42,
            ram_used_gb: 6.7,
            ram_total_gb: 16.0,
            uptime_mins: 135,
        }
    }
    pub fn start_wasapi_bridge() {}
    pub fn set_wasapi_hidden(_hidden: bool) {}
    pub fn shutdown_wasapi_bridge() {}
    pub fn set_audio_meter_active(_active: bool) {}
    pub fn read_audio_peak() -> f32 {
        0.0
    }
    pub fn read_master_volume() -> f32 {
        0.68
    }
    pub fn read_master_muted() -> bool {
        false
    }
    pub fn is_wasapi_vol_ready() -> bool {
        false
    }
    pub fn read_audio_device_name() -> String {
        String::new()
    }
    pub fn adjust_master_volume(delta: f32) -> f32 {
        (0.68 + delta).clamp(0.0, 1.0)
    }
    pub fn set_master_mute(_muted: bool) {}
    pub fn ack_ocr_hide(_seq: u32) {}
    pub fn post_ocr_restore(_notch_hwnd_raw: usize) {}
    pub fn interactive_snip_region(_notch_hwnd_raw: usize) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
}

#[allow(unused_imports)]
pub use win::{
    ack_ocr_hide, adjust_master_volume, atomic_write_file, clipboard_get_text,
    clipboard_get_text_direct, clipboard_sequence_number, clipboard_set_files, clipboard_set_text,
    current_input_language, dpapi_protect, dpapi_unprotect, enumerate_monitors,
    get_startup_enabled, init_process_job, is_ctrl_only_held, is_foreground_maximized_on_monitor,
    is_fullscreen_app_active, is_fullscreen_app_active_on_monitor, is_wasapi_vol_ready, open_path,
    open_url, pick_file_dialog, pick_file_dialog_owned, play_chime, primary_screen_width,
    query_foreground_maximized_on_monitor, read_audio_device_name, read_audio_peak,
    read_display_brightness, read_master_muted, read_master_volume, read_pc_telemetry,
    read_wifi_ssid, reveal_in_explorer, send_media_key, set_audio_meter_active, set_master_mute,
    set_startup_enabled, set_wasapi_hidden, shutdown_wasapi_bridge, start_wasapi_bridge,
    trim_memory, user_idle_seconds,
};

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let clean = hex.trim();
    if clean.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

/// Saves a secret string encrypted with Windows DPAPI via atomic write.
pub fn save_protected_secret(path: &Path, secret: &str) {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        let _ = atomic_write_file(path, b"");
        return;
    }
    if let Some(enc) = dpapi_protect(trimmed.as_bytes()) {
        let payload = format!("DPAPI:{}", encode_hex(&enc));
        if let Err(e) = atomic_write_file(path, payload.as_bytes()) {
            crate::logger::error(&format!("Failed to save protected secret: {}", e));
        }
    } else {
        crate::logger::warn("DPAPI protect unavailable; secret not saved");
    }
}

/// Loads a DPAPI-protected secret (seamlessly migrates legacy plaintext files to DPAPI).
pub fn load_protected_secret(path: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(hex) = trimmed.strip_prefix("DPAPI:") {
        if let Some(cipher) = decode_hex(hex) {
            if let Some(plain) = dpapi_unprotect(&cipher) {
                if let Ok(s) = String::from_utf8(plain) {
                    return s.trim().to_string();
                }
            }
        }
        crate::logger::warn("Could not decrypt DPAPI secret (different user or corrupted file)");
        return String::new();
    }
    // Legacy plaintext key found -> migrate immediately to DPAPI encrypted storage
    save_protected_secret(path, trimmed);
    trimmed.to_string()
}

/// Decodes a `.png` file into a crisp `target x target` bilinear RGBA thumbnail for the File Shelf.
pub fn decode_png_thumbnail(path: &Path, target: usize) -> Option<(usize, usize, Vec<u8>)> {
    if target == 0 {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "png" {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 12 * 1024 * 1024 {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let src_w = info.width as usize;
    let src_h = info.height as usize;
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let bytes = &buf[..info.buffer_size()];
    let mut rgba = vec![0u8; src_w * src_h * 4];
    match info.color_type {
        png::ColorType::Rgba => {
            let needed = rgba.len();
            if bytes.len() >= needed {
                rgba.copy_from_slice(&bytes[..needed]);
            } else {
                return None;
            }
        }
        png::ColorType::Rgb => {
            for (i, px) in bytes.chunks_exact(3).take(src_w * src_h).enumerate() {
                rgba[i * 4] = px[0];
                rgba[i * 4 + 1] = px[1];
                rgba[i * 4 + 2] = px[2];
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (i, px) in bytes.chunks_exact(2).take(src_w * src_h).enumerate() {
                rgba[i * 4] = px[0];
                rgba[i * 4 + 1] = px[0];
                rgba[i * 4 + 2] = px[0];
                rgba[i * 4 + 3] = px[1];
            }
        }
        png::ColorType::Grayscale => {
            for (i, &g) in bytes.iter().take(src_w * src_h).enumerate() {
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = 255;
            }
        }
        _ => return None,
    }
    // Center-crop square and bilinear-downsample to target x target
    let side = src_w.min(src_h);
    let off_x = (src_w - side) / 2;
    let off_y = (src_h - side) / 2;
    let mut out = vec![0u8; target * target * 4];
    for dy in 0..target {
        let fy = ((dy as f32 + 0.5) / target as f32 * side as f32 - 0.5).clamp(0.0, (side - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(side - 1);
        let ty = fy - y0 as f32;
        for dx in 0..target {
            let fx = ((dx as f32 + 0.5) / target as f32 * side as f32 - 0.5).clamp(0.0, (side - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(side - 1);
            let tx = fx - x0 as f32;
            let p00 = ((off_y + y0) * src_w + (off_x + x0)) * 4;
            let p10 = ((off_y + y0) * src_w + (off_x + x1)) * 4;
            let p01 = ((off_y + y1) * src_w + (off_x + x0)) * 4;
            let p11 = ((off_y + y1) * src_w + (off_x + x1)) * 4;
            let dst = (dy * target + dx) * 4;
            for c in 0..4 {
                let top = rgba[p00 + c] as f32 * (1.0 - tx) + rgba[p10 + c] as f32 * tx;
                let bot = rgba[p01 + c] as f32 * (1.0 - tx) + rgba[p11 + c] as f32 * tx;
                out[dst + c] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some((target, target, out))
}

/// Runs interactive region-snip + offline Windows.Media.Ocr Smart OCR in a background thread.
pub fn spawn_smart_ocr(notch_hwnd: usize, tx: Sender<Result<String, String>>) {
    let tx_fallback = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("ocr".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;

                // 1. Let user drag a crisp region over the frozen dimmed screen
                let Some((w, h, rgba)) = win::interactive_snip_region(notch_hwnd) else {
                    let _ = tx.send(Err("Cancelled".to_string()));
                    return;
                };

                // 2. Encode ONLY the snipped region to a PID-unique temp PNG
                let tmp_path = std::env::temp_dir().join(format!(
                    "sakubar_ocr_{}_{}.png",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0)
                ));
                let write_ok = (|| -> Result<(), String> {
                    let file = std::fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
                    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
                    writer.write_image_data(&rgba).map_err(|e| e.to_string())
                })();
                if let Err(e) = write_ok {
                    let _ = std::fs::remove_file(&tmp_path);
                    let _ = tx.send(Err(format!("Failed to encode snipped image: {}", e)));
                    return;
                }

                // 3. Run offline WinRT Windows.Media.Ocr on the cropped PNG using System32 full path
                const PS_OCR: &str = r#"
$utf8 = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = $utf8
$OutputEncoding = $utf8
$tmp = $env:LN_OCR_PNG
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
    $null = [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
    $null = [Windows.Media.Ocr.OcrEngine,Windows.Media.Ocr,ContentType=WindowsRuntime]
    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
    function Await($WinRtTask, $ResultType) {
        $asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
        $netTask = $asTask.Invoke($null, @($WinRtTask))
        $netTask.Wait(-1) | Out-Null
        $netTask.Result
    }
    $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($tmp)) ([Windows.Storage.StorageFile])
    $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $sbmp = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $engine) { Write-Error "Windows has no OCR language installed."; exit 1 }
    $res = Await ($engine.RecognizeAsync($sbmp)) ([Windows.Media.Ocr.OcrResult])
    Write-Output $res.Text
} finally {
    Remove-Item $tmp -ErrorAction SilentlyContinue
}
"#;
                let sys_root = std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
                let ps_exe = sys_root
                    .join("System32")
                    .join("WindowsPowerShell")
                    .join("v1.0")
                    .join("powershell.exe");
                let out = std::process::Command::new(&ps_exe)
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        PS_OCR,
                    ])
                    .env("LN_OCR_PNG", &tmp_path)
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
                let _ = std::fs::remove_file(&tmp_path);
                match out {
                    Ok(o) if o.status.success() => {
                        let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        if text.is_empty() {
                            let _ = tx.send(Err("No readable text found in selected region.".to_string()));
                        } else {
                            let _ = tx.send(Ok(text));
                        }
                    }
                    Ok(o) => {
                        crate::logger::warn(&format!("Smart OCR exited with status {:?}", o.status.code()));
                        let _ = tx.send(Err("Could not read text from region. Ensure Windows OCR language is installed.".to_string()));
                    }
                    Err(e) => {
                        crate::logger::error(&format!("Smart OCR spawn error: {}", e));
                        let _ = tx.send(Err("Smart OCR is unavailable on this system.".to_string()));
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = (notch_hwnd, tx.send(Err("Smart OCR requires Windows.".to_string())));
            }
        });
    if spawned.is_err() {
        win::post_ocr_restore(notch_hwnd);
        let _ = tx_fallback.send(Err("Smart OCR worker could not be started.".to_string()));
    }
}

#[derive(Debug, Clone)]
pub struct AiRequestConfig {
    pub provider: crate::settings::AiProvider,
    pub api_key: String,
    pub model: String,
    pub base_url: String,
}

/// Sends an async AI query via zero-subprocess native `winhttp.dll` (18s timeout),
/// supporting Gemini (Google AI Studio) and OpenAI-compatible endpoints
/// (OpenAI, OpenRouter, Groq, DeepSeek, Custom / local Ollama / LM Studio).
pub fn spawn_ai_ask(cfg: AiRequestConfig, prompt: String, tx: Sender<Result<String, String>>) {
    let _ = std::thread::Builder::new()
        .name("ai-ask".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let key = cfg.api_key.trim();
            let q = prompt.trim();
            if q.is_empty() {
                let _ = tx.send(Err("Missing prompt.".to_string()));
                return;
            }
            if cfg.provider.requires_api_key() && key.is_empty() {
                let _ = tx.send(Err(format!(
                    "Missing {} API key.",
                    cfg.provider.label()
                )));
                return;
            }
            let model = if cfg.model.trim().is_empty() {
                cfg.provider.default_model().to_string()
            } else {
                cfg.model.trim().to_string()
            };
            let full_prompt = format!("Answer concisely in 1-3 short sentences: {}", q);

            let (url, body, headers): (String, String, Vec<(&'static str, String)>) =
                if cfg.provider == crate::settings::AiProvider::Gemini {
                    let clean_model: String = model
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                        .collect();
                    let mdl = if clean_model.is_empty() {
                        cfg.provider.default_model()
                    } else {
                        clean_model.as_str()
                    };
                    let u = format!(
                        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                        mdl
                    );
                    let b = format!(
                        "{{\"contents\":[{{\"parts\":[{{\"text\":\"{}\"}}]}}]}}",
                        crate::http::json_escape(&full_prompt)
                    );
                    (u, b, vec![("x-goog-api-key", key.to_string())])
                } else {
                    let u = if cfg.provider == crate::settings::AiProvider::Custom {
                        let raw = cfg.base_url.trim();
                        if raw.is_empty() {
                            cfg.provider.default_endpoint().to_string()
                        } else {
                            raw.to_string()
                        }
                    } else {
                        cfg.provider.default_endpoint().to_string()
                    };
                    let b = format!(
                        "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
                        crate::http::json_escape(&model),
                        crate::http::json_escape(&full_prompt)
                    );
                    let mut h: Vec<(&'static str, String)> = Vec::new();
                    if !key.is_empty() {
                        h.push(("Authorization", format!("Bearer {}", key)));
                    }
                    if cfg.provider == crate::settings::AiProvider::OpenRouter {
                        h.push(("HTTP-Referer", "https://github.com/XhortG/SakuBar".to_string()));
                        h.push(("X-Title", "SakuBar".to_string()));
                    }
                    (u, b, h)
                };

            let hdr_refs: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (*k, v.as_str()))
                .collect();

            match crate::http::http_post_json(&url, &hdr_refs, &body, 18_000) {
                Ok(resp) => {
                    let extracted = if cfg.provider == crate::settings::AiProvider::Gemini {
                        crate::http::json_extract_string(&resp, "text")
                    } else {
                        crate::http::json_extract_openai_content(&resp)
                    };
                    if let Some(ans) = extracted {
                        let clean = ans.trim().to_string();
                        if !clean.is_empty() {
                            let _ = tx.send(Ok(clean));
                            return;
                        }
                    }
                    if let Some(api_err) = crate::http::json_extract_api_error(&resp) {
                        let short: String = api_err.trim().chars().take(160).collect();
                        let _ = tx.send(Err(format!("{} error: {}", cfg.provider.label(), short)));
                        return;
                    }
                    let _ = tx.send(Err(format!("{} returned an empty response.", cfg.provider.label())));
                }
                Err(e) => {
                    crate::logger::warn(&format!("{} AI request failed: {}", cfg.provider.label(), e));
                    let msg = if cfg.provider == crate::settings::AiProvider::Custom {
                        format!("Could not reach custom endpoint ({}). Check URL & local server.", e)
                    } else {
                        format!(
                            "Could not reach {} ({}). Check your API key, model, and connection.",
                            cfg.provider.label(),
                            e
                        )
                    };
                    let _ = tx.send(Err(msg));
                }
            }
        });
}

/// Fetches and parses a remote `.ics` calendar URL via native `winhttp.dll`.
pub fn spawn_ics_fetch(url: String, tx: Sender<Vec<crate::http::IcsEvent>>) {
    let trimmed = url.trim().to_string();
    if trimmed.is_empty() || (!trimmed.starts_with("https://") && !trimmed.starts_with("http://")) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("ics-fetch".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            if let Ok(raw) = crate::http::http_get(&trimmed, &[], 10_000) {
                let events = crate::http::parse_ics(&raw);
                let _ = tx.send(events);
            }
        });
}
