#![windows_subsystem = "windows"]

use mouse_debouncer_core::config::AppConfig;
use mouse_debouncer_core::debounce::clamp_ms;
use mouse_debouncer_core::icon::render_badge_bgra;
use mouse_debouncer_core::win32::*;
use mouse_debouncer_core::{
    APP_EXE_NAME, APP_NAME, APP_VERSION, DEFAULT_DEBOUNCE_MS, RUN_VALUE_NAME, UNINSTALL_EXE_NAME,
};
use std::cell::RefCell;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

static EMBEDDED_APP_EXE: &[u8] = include_bytes!(env!("EMBED_APP_BIN"));

const SETUP_WND_CLASS: &str = "MouseDebouncerSetupWindow_v1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOGPIXELSX: i32 = 88;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const DT_LEFT: UINT = 0x0000_0000;
const DT_SINGLELINE: UINT = 0x0000_0020;
const DT_VCENTER: UINT = 0x0000_0004;
const DI_NORMAL: UINT = 0x0003;

const IDC_DIR_EDIT: usize = 3001;
const IDC_BROWSE_BTN: usize = 3002;
const IDC_DEBOUNCE_COMBO: usize = 3003;
const IDC_CHK_STARTUP: usize = 3004;
const IDC_CHK_SHORTCUT: usize = 3005;
const IDC_CHK_LAUNCH: usize = 3006;
const IDC_PROGRESS: usize = 3007;
const IDC_STATUS_LBL: usize = 3008;
const IDC_ACTION_BTN: usize = 3009;
const IDC_CANCEL_BTN: usize = 3010;

const DEBOUNCE_CHOICES: &[(u32, &str)] = &[
    (500, "500 ms (0.5 s) - Recommended"),
    (300, "300 ms"),
    (200, "200 ms"),
    (150, "150 ms"),
    (120, "120 ms"),
    (80, "80 ms"),
];

#[link(name = "user32")]
extern "system" {
    fn GetDC(hWnd: HWND) -> HDC;
    fn ReleaseDC(hWnd: HWND, hDC: HDC) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
}

#[derive(Debug, Clone)]
struct CliOptions {
    uninstall: bool,
    silent: bool,
    self_test: bool,
    dir: Option<PathBuf>,
    ms: Option<u32>,
    startup: bool,
    shortcut: bool,
    launch: bool,
}

impl Default for CliOptions {
    fn default() -> Self {
        Self {
            uninstall: false,
            silent: false,
            self_test: false,
            dir: None,
            ms: None,
            startup: true,
            shortcut: true,
            launch: true,
        }
    }
}

fn parse_cli(args: &[String], exe_name: &str) -> CliOptions {
    let mut opt = CliOptions::default();
    if exe_name.to_ascii_lowercase().contains("uninstall") {
        opt.uninstall = true;
    }

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.eq_ignore_ascii_case("--uninstall") || a.eq_ignore_ascii_case("/uninstall") {
            opt.uninstall = true;
        } else if a.eq_ignore_ascii_case("--silent")
            || a.eq_ignore_ascii_case("/S")
            || a.eq_ignore_ascii_case("-s")
        {
            opt.silent = true;
        } else if a.eq_ignore_ascii_case("--self-test") {
            opt.self_test = true;
        } else if a.eq_ignore_ascii_case("--no-startup") {
            opt.startup = false;
        } else if a.eq_ignore_ascii_case("--no-shortcut") {
            opt.shortcut = false;
        } else if a.eq_ignore_ascii_case("--no-launch") {
            opt.launch = false;
        } else if a.eq_ignore_ascii_case("--dir") && i + 1 < args.len() {
            opt.dir = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if a.eq_ignore_ascii_case("--ms") && i + 1 < args.len() {
            if let Ok(v) = args[i + 1].parse::<u32>() {
                opt.ms = Some(clamp_ms(v));
            }
            i += 1;
        }
        i += 1;
    }
    opt
}

fn default_install_dir() -> PathBuf {
    if let Some(local) = get_known_folder(CSIDL_LOCAL_APPDATA) {
        return local.join("Programs").join("MouseDebouncer");
    }
    PathBuf::from(r"C:\Program Files\MouseDebouncer")
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    get_known_folder(CSIDL_PROGRAMS).map(|p| p.join("Mouse Debouncer.lnk"))
}

fn resolve_uninstall_dir() -> PathBuf {
    if let Some(loc) = reg_get_string(UNINSTALL_KEY_PATH, "InstallLocation") {
        if !loc.trim().is_empty() {
            return PathBuf::from(loc.trim());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.to_path_buf();
        }
    }
    default_install_dir()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let na = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let nb = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    na.to_string_lossy()
        .eq_ignore_ascii_case(&nb.to_string_lossy())
}

fn write_file_with_retry(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..8 {
        match fs::write(path, data) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 7 {
                    unsafe { Sleep(150) };
                }
            }
        }
    }
    Err(format!("Could not write '{}': {}", path.display(), last_err))
}

#[derive(Clone)]
struct InstallParams {
    dir: PathBuf,
    debounce_ms: u32,
    force_write_config: bool,
    startup: bool,
    shortcut: bool,
    launch: bool,
}

fn perform_install<F: FnMut(u32, &str)>(
    params: &InstallParams,
    mut on_progress: F,
) -> Result<(), String> {
    on_progress(10, "Stopping any running Mouse Debouncer instance...");
    stop_running_instances(APP_EXE_NAME);

    on_progress(25, "Creating installation folder...");
    fs::create_dir_all(&params.dir)
        .map_err(|e| format!("Failed to create folder '{}': {}", params.dir.display(), e))?;

    let app_exe = params.dir.join(APP_EXE_NAME);
    on_progress(45, "Installing MouseDebouncer.exe...");
    write_file_with_retry(&app_exe, EMBEDDED_APP_EXE)?;

    let uninstall_exe = params.dir.join(UNINSTALL_EXE_NAME);
    on_progress(60, "Installing uninstaller...");
    if let Ok(cur_exe) = std::env::current_exe() {
        if !same_path(&cur_exe, &uninstall_exe) {
            let self_bytes = fs::read(&cur_exe)
                .map_err(|e| format!("Failed to read installer binary: {}", e))?;
            write_file_with_retry(&uninstall_exe, &self_bytes)?;
        }
    }

    on_progress(72, "Writing configuration...");
    let cfg_path = params.dir.join("config.txt");
    if params.force_write_config || !cfg_path.exists() {
        let cfg = AppConfig {
            debounce_ms: clamp_ms(params.debounce_ms),
            enabled: true,
        };
        cfg.save_to(&cfg_path)
            .map_err(|e| format!("Failed to save config.txt: {}", e))?;
    }

    on_progress(82, "Registering in Windows Installed Apps...");
    let app_size = fs::metadata(&app_exe).map(|m| m.len()).unwrap_or(0);
    let uninst_size = fs::metadata(&uninstall_exe).map(|m| m.len()).unwrap_or(0);
    let est_kb = (((app_size + uninst_size) / 1024).max(1)) as DWORD;

    let display_icon = format!("{},0", app_exe.display());
    let uninst_cmd = format!("\"{}\" --uninstall", uninstall_exe.display());
    let quiet_uninst_cmd = format!("\"{}\" --uninstall --silent", uninstall_exe.display());

    reg_set_string(UNINSTALL_KEY_PATH, "DisplayName", APP_NAME);
    reg_set_string(UNINSTALL_KEY_PATH, "DisplayVersion", APP_VERSION);
    reg_set_string(UNINSTALL_KEY_PATH, "Publisher", APP_NAME);
    reg_set_string(
        UNINSTALL_KEY_PATH,
        "InstallLocation",
        &params.dir.to_string_lossy(),
    );
    reg_set_string(UNINSTALL_KEY_PATH, "DisplayIcon", &display_icon);
    reg_set_string(UNINSTALL_KEY_PATH, "UninstallString", &uninst_cmd);
    reg_set_string(UNINSTALL_KEY_PATH, "QuietUninstallString", &quiet_uninst_cmd);
    reg_set_dword(UNINSTALL_KEY_PATH, "NoModify", 1);
    reg_set_dword(UNINSTALL_KEY_PATH, "NoRepair", 1);
    reg_set_dword(UNINSTALL_KEY_PATH, "EstimatedSize", est_kb);

    set_autostart(params.startup, &app_exe);

    if params.shortcut {
        on_progress(90, "Creating Start Menu shortcut...");
        if let Some(lnk) = start_menu_shortcut_path() {
            create_shortcut(
                &lnk,
                &app_exe,
                &params.dir,
                "Fix faulty mouse double-clicking with software debounce",
            );
        }
    }

    if params.launch {
        on_progress(96, "Launching Mouse Debouncer...");
        if !shell_open(&app_exe, "", &params.dir) {
            return Err("Installed successfully, but failed to launch MouseDebouncer.exe.".into());
        }
    }

    on_progress(100, "Installation complete! Mouse left-click is now protected.");
    Ok(())
}

fn perform_uninstall<F: FnMut(u32, &str)>(
    install_dir: &Path,
    mut on_progress: F,
) -> Result<(), String> {
    on_progress(15, "Stopping Mouse Debouncer...");
    stop_running_instances(APP_EXE_NAME);

    on_progress(35, "Removing startup & registry entries...");
    reg_delete_value(RUN_KEY_PATH, RUN_VALUE_NAME);
    reg_delete_key(UNINSTALL_KEY_PATH);

    on_progress(55, "Removing Start Menu shortcut...");
    if let Some(lnk) = start_menu_shortcut_path() {
        let _ = fs::remove_file(lnk);
    }

    on_progress(75, "Removing installed files...");
    let app_exe = install_dir.join(APP_EXE_NAME);
    let cfg_file = install_dir.join("config.txt");
    let uninst_exe = install_dir.join(UNINSTALL_EXE_NAME);

    let _ = fs::remove_file(&app_exe);
    let _ = fs::remove_file(&cfg_file);

    let cur_exe = std::env::current_exe().ok();
    let self_inside = cur_exe
        .as_ref()
        .map(|p| same_path(p, &uninst_exe))
        .unwrap_or(false);

    if self_inside {
        // Safely delete only our own uninstall.exe and remove folder only if empty.
        // Use raw_arg so cmd.exe receives intact quotes (not \" escapes), and move cwd
        // to %TEMP% so cmd.exe doesn't hold an open handle on install_dir.
        let raw_cmd = format!(
            "/C \"ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" > nul 2>&1 & rmdir \"{}\" > nul 2>&1\"",
            uninst_exe.display(),
            install_dir.display()
        );
        let _ = Command::new("cmd.exe")
            .raw_arg(raw_cmd)
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    } else {
        let _ = fs::remove_file(&uninst_exe);
        let _ = fs::remove_dir(install_dir);
    }

    on_progress(100, "Mouse Debouncer has been completely uninstalled.");
    Ok(())
}

// ---------- Native Win32 GUI ----------

struct UiState {
    uninstall_mode: bool,
    completed: bool,
    install_dir: PathBuf,
    dpi: i32,
    header_icon: HICON,
    font_title: HFONT,
    font_sub: HFONT,
    font_body: HFONT,
    font_bold: HFONT,
    bg_body: HBRUSH,
    bg_white: HBRUSH,
    bg_footer: HBRUSH,
    hwnd_dir: HWND,
    hwnd_combo: HWND,
    hwnd_startup: HWND,
    hwnd_shortcut: HWND,
    hwnd_launch: HWND,
    hwnd_browse: HWND,
    hwnd_progress: HWND,
    hwnd_status: HWND,
    hwnd_action: HWND,
    hwnd_cancel: HWND,
    force_write_config: bool,
}

thread_local! {
    static UI: RefCell<Option<UiState>> = const { RefCell::new(None) };
}

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn get_system_dpi() -> i32 {
    unsafe {
        let hdc = GetDC(null_mut());
        if hdc.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(null_mut(), hdc);
        if dpi > 0 { dpi } else { 96 }
    }
}

fn make_font(pt_size: i32, weight: i32, dpi: i32) -> HFONT {
    let height = -((pt_size * dpi + 36) / 72);
    let face = to_wide("Segoe UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        )
    }
}

fn get_wnd_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        from_wide_null(&buf[..copied.max(0) as usize])
    }
}

fn set_wnd_text(hwnd: HWND, text: &str) {
    let w = to_wide(text);
    unsafe {
        SetWindowTextW(hwnd, w.as_ptr());
    }
}

fn set_progress(hwnd_prog: HWND, hwnd_status: HWND, pct: u32, text: &str) {
    unsafe {
        if !hwnd_prog.is_null() {
            SendMessageW(hwnd_prog, PBM_SETPOS, pct as usize, 0);
        }
        if !hwnd_status.is_null() {
            set_wnd_text(hwnd_status, text);
            UpdateWindow(hwnd_status);
        }
        if !hwnd_prog.is_null() {
            UpdateWindow(hwnd_prog);
        }
    }
}

fn is_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
}

fn create_ctrl(
    class: &str,
    text: &str,
    ex_style: DWORD,
    style: DWORD,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: HWND,
    id: usize,
    font: HFONT,
    hinst: HINSTANCE,
) -> HWND {
    let cls_w = to_wide(class);
    let txt_w = to_wide(text);
    unsafe {
        let hwnd = CreateWindowExW(
            ex_style,
            cls_w.as_ptr(),
            txt_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            parent,
            id as HMENU,
            hinst,
            null_mut(),
        );
        if !hwnd.is_null() && !font.is_null() {
            SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
        }
        hwnd
    }
}

fn on_action_clicked(hwnd: HWND) {
    let (completed, uninstall_mode, install_dir, params) = UI.with(|cell| {
        let opt = cell.borrow();
        let st = match opt.as_ref() {
            Some(s) => s,
            None => return (true, false, PathBuf::new(), None),
        };
        if st.completed {
            return (true, st.uninstall_mode, st.install_dir.clone(), None);
        }
        if st.uninstall_mode {
            return (false, true, st.install_dir.clone(), None);
        }

        let dir_txt = get_wnd_text(st.hwnd_dir);
        let dir = if dir_txt.trim().is_empty() {
            default_install_dir()
        } else {
            PathBuf::from(dir_txt.trim())
        };
        let sel = unsafe { SendMessageW(st.hwnd_combo, CB_GETCURSEL, 0, 0) };
        let ms = DEBOUNCE_CHOICES
            .get(sel.max(0) as usize)
            .map(|c| c.0)
            .unwrap_or(DEFAULT_DEBOUNCE_MS);
        let p = InstallParams {
            dir: dir.clone(),
            debounce_ms: ms,
            force_write_config: st.force_write_config || sel != 0,
            startup: is_checked(st.hwnd_startup),
            shortcut: is_checked(st.hwnd_shortcut),
            launch: is_checked(st.hwnd_launch),
        };
        (false, false, dir, Some(p))
    });

    if completed {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        return;
    }

    let (hwnd_prog, hwnd_status, hwnd_action, hwnd_cancel) = UI.with(|cell| {
        let opt = cell.borrow();
        let st = opt.as_ref().unwrap();
        unsafe {
            EnableWindow(st.hwnd_action, FALSE);
            EnableWindow(st.hwnd_cancel, FALSE);
            if !st.hwnd_dir.is_null() {
                EnableWindow(st.hwnd_dir, FALSE);
                EnableWindow(st.hwnd_browse, FALSE);
                EnableWindow(st.hwnd_combo, FALSE);
                EnableWindow(st.hwnd_startup, FALSE);
                EnableWindow(st.hwnd_shortcut, FALSE);
                EnableWindow(st.hwnd_launch, FALSE);
            }
            ShowWindow(st.hwnd_progress, SW_SHOW);
        }
        (st.hwnd_progress, st.hwnd_status, st.hwnd_action, st.hwnd_cancel)
    });

    let result = if uninstall_mode {
        perform_uninstall(&install_dir, |pct, msg| {
            set_progress(hwnd_prog, hwnd_status, pct, msg);
        })
    } else if let Some(p) = params {
        perform_install(&p, |pct, msg| {
            set_progress(hwnd_prog, hwnd_status, pct, msg);
        })
    } else {
        Ok(())
    };

    match result {
        Ok(()) => {
            UI.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.completed = true;
                }
            });
            set_wnd_text(hwnd_action, "Finish");
            unsafe {
                EnableWindow(hwnd_action, TRUE);
                ShowWindow(hwnd_cancel, SW_HIDE);
            }
        }
        Err(err) => {
            set_progress(hwnd_prog, hwnd_status, 0, "Operation failed.");
            let title_w = to_wide("Mouse Debouncer Setup Error");
            let msg_w = to_wide(&err);
            unsafe {
                MessageBoxW(hwnd, msg_w.as_ptr(), title_w.as_ptr(), MB_OK | MB_ICONERROR);
                EnableWindow(hwnd_action, TRUE);
                EnableWindow(hwnd_cancel, TRUE);
            }
        }
    }
}

unsafe extern "system" fn setup_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);

            UI.with(|cell| {
                if let Some(ref st) = *cell.borrow() {
                    let s = |v: i32| scale(v, st.dpi);
                    let hdr_h = s(76);
                    let ftr_y = rc.bottom - s(54);

                    let hdr_rc = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: hdr_h,
                    };
                    FillRect(hdc, &hdr_rc, st.bg_white);

                    let body_rc = RECT {
                        left: 0,
                        top: hdr_h,
                        right: rc.right,
                        bottom: ftr_y,
                    };
                    FillRect(hdc, &body_rc, st.bg_body);

                    let ftr_rc = RECT {
                        left: 0,
                        top: ftr_y,
                        right: rc.right,
                        bottom: rc.bottom,
                    };
                    FillRect(hdc, &ftr_rc, st.bg_footer);

                    let line_br = CreateSolidBrush(rgb(226, 232, 240));
                    let line1 = RECT {
                        left: 0,
                        top: hdr_h,
                        right: rc.right,
                        bottom: hdr_h + s(1),
                    };
                    let line2 = RECT {
                        left: 0,
                        top: ftr_y,
                        right: rc.right,
                        bottom: ftr_y + s(1),
                    };
                    FillRect(hdc, &line1, line_br);
                    FillRect(hdc, &line2, line_br);
                    DeleteObject(line_br);

                    if !st.header_icon.is_null() {
                        DrawIconEx(
                            hdc,
                            s(20),
                            s(14),
                            st.header_icon,
                            s(48),
                            s(48),
                            0,
                            null_mut(),
                            DI_NORMAL,
                        );
                    }

                    SetBkMode(hdc, TRANSPARENT);
                    let title = if st.uninstall_mode {
                        "Uninstall Mouse Debouncer"
                    } else {
                        "Mouse Debouncer Setup"
                    };
                    let sub = if st.uninstall_mode {
                        "Remove application, startup entry, and shortcuts"
                    } else {
                        "Version 1.0.0  •  100% Native Rust Utility"
                    };

                    let old_font = SelectObject(hdc, st.font_title);
                    SetTextColor(hdc, rgb(15, 23, 42));
                    let mut tr = RECT {
                        left: s(82),
                        top: s(16),
                        right: rc.right - s(16),
                        bottom: s(44),
                    };
                    let tw = to_wide(title);
                    DrawTextW(hdc, tw.as_ptr(), -1, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER);

                    SelectObject(hdc, st.font_sub);
                    SetTextColor(hdc, rgb(100, 116, 139));
                    let mut sr = RECT {
                        left: s(82),
                        top: s(42),
                        right: rc.right - s(16),
                        bottom: s(64),
                    };
                    let sw = to_wide(sub);
                    DrawTextW(hdc, sw.as_ptr(), -1, &mut sr, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                    SelectObject(hdc, old_font);
                }
            });

            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = w_param as HDC;
            let mut brush: HBRUSH = null_mut();
            UI.with(|cell| {
                if let Some(ref st) = *cell.borrow() {
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, rgb(30, 41, 59));
                    brush = st.bg_body;
                }
            });
            if !brush.is_null() {
                brush as LRESULT
            } else {
                DefWindowProcW(hwnd, msg, w_param, l_param)
            }
        }
        WM_COMMAND => {
            let id = w_param & 0xFFFF;
            match id {
                IDC_BROWSE_BTN => {
                    if let Some(folder) =
                        browse_for_folder(hwnd, "Choose installation folder for Mouse Debouncer:")
                    {
                        let target = if folder
                            .file_name()
                            .map(|n| n.to_string_lossy().eq_ignore_ascii_case("MouseDebouncer"))
                            .unwrap_or(false)
                        {
                            folder
                        } else {
                            folder.join("MouseDebouncer")
                        };
                        UI.with(|cell| {
                            if let Some(ref st) = *cell.borrow() {
                                set_wnd_text(st.hwnd_dir, &target.to_string_lossy());
                            }
                        });
                    }
                }
                IDC_ACTION_BTN => {
                    on_action_clicked(hwnd);
                }
                IDC_CANCEL_BTN => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            UI.with(|cell| {
                if let Some(st) = cell.borrow_mut().take() {
                    if !st.header_icon.is_null() {
                        DestroyIcon(st.header_icon);
                    }
                    if !st.font_title.is_null() {
                        DeleteObject(st.font_title);
                    }
                    if !st.font_sub.is_null() {
                        DeleteObject(st.font_sub);
                    }
                    if !st.font_body.is_null() {
                        DeleteObject(st.font_body);
                    }
                    if !st.font_bold.is_null() {
                        DeleteObject(st.font_bold);
                    }
                    if !st.bg_body.is_null() {
                        DeleteObject(st.bg_body);
                    }
                    if !st.bg_white.is_null() {
                        DeleteObject(st.bg_white);
                    }
                    if !st.bg_footer.is_null() {
                        DeleteObject(st.bg_footer);
                    }
                }
            });
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn run_gui(opt: CliOptions) -> i32 {
    unsafe {
        SetProcessDPIAware();
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as DWORD,
            dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS,
        };
        InitCommonControlsEx(&icc);
    }

    let dpi = get_system_dpi();
    let s = |v: i32| scale(v, dpi);
    let hinst = unsafe { GetModuleHandleW(null()) };

    let bgra48 = render_badge_bgra(48, (22, 163, 74));
    let header_icon = create_hicon_from_bgra(48, &bgra48);
    let font_title = make_font(15, FW_BOLD, dpi);
    let font_sub = make_font(9, FW_NORMAL, dpi);
    let font_body = make_font(9, FW_NORMAL, dpi);
    let font_bold = make_font(9, FW_SEMIBOLD, dpi);
    let bg_body = unsafe { CreateSolidBrush(rgb(248, 250, 252)) };
    let bg_white = unsafe { CreateSolidBrush(rgb(255, 255, 255)) };
    let bg_footer = unsafe { CreateSolidBrush(rgb(241, 245, 249)) };

    let class_w = to_wide(SETUP_WND_CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(setup_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: header_icon,
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW as *const u16) },
        hbrBackground: bg_body,
        lpszMenuName: null(),
        lpszClassName: class_w.as_ptr(),
        hIconSm: header_icon,
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let win_w = s(500);
    let win_h = if opt.uninstall { s(295) } else { s(405) };
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let pos_x = ((screen_w - win_w) / 2).max(0);
    let pos_y = ((screen_h - win_h) / 2).max(0);

    let title = if opt.uninstall {
        "Uninstall Mouse Debouncer"
    } else {
        "Mouse Debouncer Setup"
    };
    let title_w = to_wide(title);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            style,
            pos_x,
            pos_y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return 1;
    }

    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, header_icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, header_icon as isize);
    }
    let client_w = rc.right;
    let ftr_y = rc.bottom - s(54);
    let pad = s(22);

    let install_dir = if opt.uninstall {
        opt.dir.clone().unwrap_or_else(resolve_uninstall_dir)
    } else {
        opt.dir.clone().unwrap_or_else(default_install_dir)
    };

    let (hwnd_dir, hwnd_browse, hwnd_combo, hwnd_startup, hwnd_shortcut, hwnd_launch, hwnd_progress, hwnd_status) =
        if opt.uninstall {
            let desc = format!(
                "This will stop Mouse Debouncer and remove files from:\r\n{}",
                install_dir.display()
            );
            create_ctrl(
                "STATIC",
                &desc,
                0,
                SS_LEFT,
                pad,
                s(96),
                client_w - pad * 2,
                s(42),
                hwnd,
                0,
                font_body,
                hinst,
            );
            let prog = create_ctrl(
                "msctls_progress32",
                "",
                0,
                PBS_SMOOTH,
                pad,
                ftr_y - s(48),
                client_w - pad * 2,
                s(16),
                hwnd,
                IDC_PROGRESS,
                font_body,
                hinst,
            );
            unsafe {
                SendMessageW(prog, PBM_SETRANGE, 0, (100usize << 16) as isize);
                ShowWindow(prog, SW_HIDE);
            }
            let st_lbl = create_ctrl(
                "STATIC",
                "Ready to uninstall.",
                0,
                SS_LEFT,
                pad,
                ftr_y - s(26),
                client_w - pad * 2,
                s(18),
                hwnd,
                IDC_STATUS_LBL,
                font_body,
                hinst,
            );
            (
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                prog,
                st_lbl,
            )
        } else {
            create_ctrl(
                "STATIC",
                "Install folder:",
                0,
                SS_LEFT,
                pad,
                s(92),
                client_w - pad * 2,
                s(18),
                hwnd,
                0,
                font_bold,
                hinst,
            );
            let edit_w = client_w - pad * 2 - s(92);
            let edit = create_ctrl(
                "EDIT",
                &install_dir.to_string_lossy(),
                WS_EX_CLIENTEDGE,
                ES_AUTOHSCROLL | WS_TABSTOP,
                pad,
                s(112),
                edit_w,
                s(24),
                hwnd,
                IDC_DIR_EDIT,
                font_body,
                hinst,
            );
            let browse = create_ctrl(
                "BUTTON",
                "Browse...",
                0,
                BS_PUSHBUTTON | WS_TABSTOP,
                pad + edit_w + s(8),
                s(111),
                s(84),
                s(26),
                hwnd,
                IDC_BROWSE_BTN,
                font_body,
                hinst,
            );

            create_ctrl(
                "STATIC",
                "Default debounce time (blocks extra clicks inside this window):",
                0,
                SS_LEFT,
                pad,
                s(148),
                client_w - pad * 2,
                s(18),
                hwnd,
                0,
                font_bold,
                hinst,
            );
            let combo = create_ctrl(
                "COMBOBOX",
                "",
                0,
                CBS_DROPDOWNLIST | WS_TABSTOP,
                pad,
                s(168),
                s(270),
                s(160),
                hwnd,
                IDC_DEBOUNCE_COMBO,
                font_body,
                hinst,
            );
            let mut default_idx = 0usize;
            for (idx, &(ms, label)) in DEBOUNCE_CHOICES.iter().enumerate() {
                let lw = to_wide(label);
                unsafe {
                    SendMessageW(combo, CB_ADDSTRING, 0, lw.as_ptr() as isize);
                }
                if Some(ms) == opt.ms {
                    default_idx = idx;
                }
            }
            unsafe {
                SendMessageW(combo, CB_SETCURSEL, default_idx, 0);
            }

            let chk_start = create_ctrl(
                "BUTTON",
                "Start Mouse Debouncer automatically with Windows",
                0,
                BS_AUTOCHECKBOX | WS_TABSTOP,
                pad,
                s(206),
                client_w - pad * 2,
                s(22),
                hwnd,
                IDC_CHK_STARTUP,
                font_body,
                hinst,
            );
            let chk_lnk = create_ctrl(
                "BUTTON",
                "Create Start Menu shortcut",
                0,
                BS_AUTOCHECKBOX | WS_TABSTOP,
                pad,
                s(230),
                client_w - pad * 2,
                s(22),
                hwnd,
                IDC_CHK_SHORTCUT,
                font_body,
                hinst,
            );
            let chk_run = create_ctrl(
                "BUTTON",
                "Launch Mouse Debouncer when setup finishes",
                0,
                BS_AUTOCHECKBOX | WS_TABSTOP,
                pad,
                s(254),
                client_w - pad * 2,
                s(22),
                hwnd,
                IDC_CHK_LAUNCH,
                font_body,
                hinst,
            );
            unsafe {
                SendMessageW(
                    chk_start,
                    BM_SETCHECK,
                    if opt.startup { BST_CHECKED } else { BST_UNCHECKED },
                    0,
                );
                SendMessageW(
                    chk_lnk,
                    BM_SETCHECK,
                    if opt.shortcut { BST_CHECKED } else { BST_UNCHECKED },
                    0,
                );
                SendMessageW(
                    chk_run,
                    BM_SETCHECK,
                    if opt.launch { BST_CHECKED } else { BST_UNCHECKED },
                    0,
                );
            }

            let prog = create_ctrl(
                "msctls_progress32",
                "",
                0,
                PBS_SMOOTH,
                pad,
                ftr_y - s(46),
                client_w - pad * 2,
                s(16),
                hwnd,
                IDC_PROGRESS,
                font_body,
                hinst,
            );
            unsafe {
                SendMessageW(prog, PBM_SETRANGE, 0, (100usize << 16) as isize);
                ShowWindow(prog, SW_HIDE);
            }
            let st_lbl = create_ctrl(
                "STATIC",
                "Ready to install.",
                0,
                SS_LEFT,
                pad,
                ftr_y - s(26),
                client_w - pad * 2,
                s(18),
                hwnd,
                IDC_STATUS_LBL,
                font_body,
                hinst,
            );
            (edit, browse, combo, chk_start, chk_lnk, chk_run, prog, st_lbl)
        };

    let action_label = if opt.uninstall { "Uninstall" } else { "Install" };
    let action_btn = create_ctrl(
        "BUTTON",
        action_label,
        0,
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        client_w - s(204),
        ftr_y + s(13),
        s(88),
        s(28),
        hwnd,
        IDC_ACTION_BTN,
        font_bold,
        hinst,
    );
    let cancel_btn = create_ctrl(
        "BUTTON",
        "Cancel",
        0,
        BS_PUSHBUTTON | WS_TABSTOP,
        client_w - s(108),
        ftr_y + s(13),
        s(86),
        s(28),
        hwnd,
        IDC_CANCEL_BTN,
        font_body,
        hinst,
    );

    UI.with(|cell| {
        *cell.borrow_mut() = Some(UiState {
            uninstall_mode: opt.uninstall,
            completed: false,
            install_dir,
            dpi,
            header_icon,
            font_title,
            font_sub,
            font_body,
            font_bold,
            bg_body,
            bg_white,
            bg_footer,
            hwnd_dir,
            hwnd_combo,
            hwnd_startup,
            hwnd_shortcut,
            hwnd_launch,
            hwnd_browse,
            hwnd_progress,
            hwnd_status,
            hwnd_action: action_btn,
            hwnd_cancel: cancel_btn,
            force_write_config: opt.ms.is_some(),
        });
    });

    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}

fn run_self_tests() -> i32 {
    let args = vec![
        "--silent".to_string(),
        "--dir".to_string(),
        r"C:\Test\MD".to_string(),
        "--ms".to_string(),
        "200".to_string(),
        "--no-startup".to_string(),
    ];
    let parsed = parse_cli(&args, "MouseDebouncer-Setup.exe");
    if !parsed.silent
        || parsed.uninstall
        || parsed.dir != Some(PathBuf::from(r"C:\Test\MD"))
        || parsed.ms != Some(200)
        || parsed.startup
        || !parsed.shortcut
        || !parsed.launch
    {
        write_stdout_line("FAIL: installer CLI parse");
        return 1;
    }

    let un = parse_cli(&[], "uninstall.exe");
    if !un.uninstall {
        write_stdout_line("FAIL: uninstall exe name detection");
        return 1;
    }

    if EMBEDDED_APP_EXE.len() < 10_000 || &EMBEDDED_APP_EXE[0..2] != b"MZ" {
        write_stdout_line("FAIL: embedded PE invalid");
        return 1;
    }

    write_stdout_line(&format!(
        "INSTALLER SELF-TESTS PASSED (embedded exe = {} bytes)",
        EMBEDDED_APP_EXE.len()
    ));
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_default();
    let opt = parse_cli(&args, &exe_name);

    let code = if opt.self_test {
        run_self_tests()
    } else if opt.silent {
        if opt.uninstall {
            let dir = opt.dir.unwrap_or_else(resolve_uninstall_dir);
            match perform_uninstall(&dir, |_, _| {}) {
                Ok(()) => 0,
                Err(e) => {
                    write_stdout_line(&e);
                    1
                }
            }
        } else {
            let params = InstallParams {
                dir: opt.dir.unwrap_or_else(default_install_dir),
                debounce_ms: opt.ms.unwrap_or(DEFAULT_DEBOUNCE_MS),
                force_write_config: opt.ms.is_some(),
                startup: opt.startup,
                shortcut: opt.shortcut,
                launch: opt.launch,
            };
            match perform_install(&params, |_, _| {}) {
                Ok(()) => 0,
                Err(e) => {
                    write_stdout_line(&e);
                    1
                }
            }
        }
    } else {
        run_gui(opt)
    };

    std::process::exit(code);
}
