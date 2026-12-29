#![windows_subsystem = "windows"]

use mouse_debouncer_core::config::AppConfig;
use mouse_debouncer_core::debounce::{clamp_ms, DebounceEngine};
use mouse_debouncer_core::icon::render_badge_bgra;
use mouse_debouncer_core::win32::*;
use mouse_debouncer_core::{
    APP_NAME, DEFAULT_DEBOUNCE_MS, HOOK_WND_CLASS, PRESETS_MS, SINGLE_INSTANCE_MUTEX,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

const WM_TRAYICON: UINT = WM_APP + 1;
const TIMER_REFRESH_ID: usize = 1;
const TRAY_ICON_ID: UINT = 1;

const IDM_STATUS: usize = 1001;
const IDM_TOGGLE_ENABLED: usize = 1002;
const IDM_RESET_COUNTER: usize = 1003;
const IDM_TOGGLE_STARTUP: usize = 1004;
const IDM_EXIT: usize = 1005;
const IDM_PRESET_BASE: usize = 2000;

struct AppState {
    engine: DebounceEngine,
    qpc_freq: i64,
    debounce_injected: bool,
    show_tray: bool,
    hook: HHOOK,
    hwnd: HWND,
    icon_on: HICON,
    icon_off: HICON,
    tray_added: bool,
    config_path: PathBuf,
    exe_path: PathBuf,
    last_blocked: u64,
    last_ms: u32,
    last_enabled: bool,
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

struct Args {
    self_test: bool,
    debounce_injected: bool,
    show_tray: bool,
    use_mutex: bool,
    override_ms: Option<u32>,
}

fn parse_args() -> Args {
    let mut parsed = Args {
        self_test: false,
        debounce_injected: false,
        show_tray: true,
        use_mutex: true,
        override_ms: None,
    };

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        if arg.eq_ignore_ascii_case("--self-test") {
            parsed.self_test = true;
        } else if arg.eq_ignore_ascii_case("--debounce-injected") {
            parsed.debounce_injected = true;
        } else if arg.eq_ignore_ascii_case("--no-tray") {
            parsed.show_tray = false;
        } else if arg.eq_ignore_ascii_case("--no-mutex") {
            parsed.use_mutex = false;
        } else if arg.eq_ignore_ascii_case("--ms") {
            if let Some(val) = it.next() {
                if let Ok(ms) = val.parse::<u32>() {
                    parsed.override_ms = Some(clamp_ms(ms));
                }
            }
        }
    }
    parsed
}

fn run_self_tests() -> i32 {
    let flags_offset = {
        let dummy: MSLLHOOKSTRUCT = unsafe { std::mem::zeroed() };
        let base = (&dummy as *const MSLLHOOKSTRUCT) as usize;
        let field = (&dummy.flags as *const DWORD) as usize;
        field - base
    };
    if flags_offset != 12 {
        write_stdout_line(&format!("FAIL: MSLLHOOKSTRUCT.flags offset = {}", flags_offset));
        return 1;
    }

    let ms = |v: u64| v * 1_000_000;
    let mut e = DebounceEngine::new(500, true);
    let checks: &[(bool, u64, bool, &str)] = &[
        (true, 0, false, "click1 down"),
        (false, 80, false, "click1 up"),
        (true, 115, true, "bounce1 down"),
        (false, 140, true, "bounce1 up"),
        (true, 450, true, "bounce2 down"),
        (false, 490, true, "bounce2 up"),
        (true, 585, false, "click2 down"),
        (false, 650, false, "click2 up"),
        (true, 2000, false, "drag down"),
        (false, 3500, false, "drag up"),
        (true, 3520, true, "post-drag bounce down"),
        (false, 3540, true, "post-drag bounce up"),
        (true, 4005, false, "post-drag valid down"),
        (false, 4050, false, "post-drag valid up"),
        (true, 5000, false, "dup test down1"),
        (true, 5020, true, "dup test dup down"),
        (false, 5100, false, "dup test real up"),
    ];

    for &(is_down, t_ms, expected, label) in checks {
        let actual = e.should_block(is_down, ms(t_ms));
        if actual != expected {
            write_stdout_line(&format!(
                "FAIL [{}]: expected {}, got {}",
                label, expected, actual
            ));
            return 1;
        }
    }
    if e.blocked_count() != 4 {
        write_stdout_line(&format!(
            "FAIL [blocked_count]: expected 4, got {}",
            e.blocked_count()
        ));
        return 1;
    }

    e.set_enabled(false);
    if e.should_block(true, ms(5110)) || e.should_block(false, ms(5130)) {
        write_stdout_line("FAIL [disabled pass-through]");
        return 1;
    }
    e.set_enabled(true);
    if !e.should_block(true, ms(5150)) || !e.should_block(false, ms(5170)) {
        write_stdout_line("FAIL [re-enabled debounce]");
        return 1;
    }

    write_stdout_line(&format!(
        "ALL SELF-TESTS PASSED (MSLLHOOKSTRUCT.flags offset = {})",
        flags_offset
    ));
    0
}

unsafe extern "system" fn mouse_hook_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let mut should_block = false;
    let mut next_hook: HHOOK = null_mut();

    if n_code >= 0 {
        let msg = w_param as UINT;
        if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP {
            let info = &*(l_param as *const MSLLHOOKSTRUCT);
            let is_injected = (info.flags & LLMHF_INJECTED) != 0;

            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(ref mut state) = *opt {
                        next_hook = state.hook;
                        if state.debounce_injected || !is_injected {
                            let now_ns = monotonic_ns(state.qpc_freq);
                            should_block = state.engine.should_block(msg == WM_LBUTTONDOWN, now_ns);
                        }
                    }
                }
            });

            if should_block {
                return 1;
            }
            return CallNextHookEx(next_hook, n_code, w_param, l_param);
        }
    }

    APP_STATE.with(|cell| {
        if let Ok(opt) = cell.try_borrow() {
            if let Some(ref state) = *opt {
                next_hook = state.hook;
            }
        }
    });
    CallNextHookEx(next_hook, n_code, w_param, l_param)
}

fn fill_tip(buf: &mut [u16; 128], text: &str) {
    buf.fill(0);
    for (dst, ch) in buf.iter_mut().take(127).zip(text.encode_utf16()) {
        *dst = ch;
    }
}

fn update_tray(state: &mut AppState, force: bool) {
    if !state.show_tray || state.hwnd.is_null() {
        return;
    }
    let blocked = state.engine.blocked_count();
    let ms = state.engine.debounce_ms();
    let enabled = state.engine.enabled();

    if !force && blocked == state.last_blocked && ms == state.last_ms && enabled == state.last_enabled
    {
        return;
    }

    state.last_blocked = blocked;
    state.last_ms = ms;
    state.last_enabled = enabled;

    let mut nid = NOTIFYICONDATAW::default();
    nid.hWnd = state.hwnd;
    nid.uID = TRAY_ICON_ID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = if enabled { state.icon_on } else { state.icon_off };

    let tip = if enabled {
        format!("{} ON ({}ms) | Blocked: {}", APP_NAME, ms, blocked)
    } else {
        format!("{} PAUSED | Blocked: {}", APP_NAME, blocked)
    };
    fill_tip(&mut nid.szTip, &tip);

    unsafe {
        if !state.tray_added {
            Shell_NotifyIconW(NIM_ADD, &nid);
            state.tray_added = true;
        } else {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }
}

fn remove_tray(state: &mut AppState) {
    if state.tray_added && !state.hwnd.is_null() {
        let mut nid = NOTIFYICONDATAW::default();
        nid.hWnd = state.hwnd;
        nid.uID = TRAY_ICON_ID;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        state.tray_added = false;
    }
}

fn save_config(state: &AppState) {
    let cfg = AppConfig {
        debounce_ms: state.engine.debounce_ms(),
        enabled: state.engine.enabled(),
    };
    let _ = cfg.save_to(&state.config_path);
}

fn show_context_menu(hwnd: HWND) {
    let snapshot = APP_STATE.with(|cell| {
        cell.borrow().as_ref().map(|s| {
            (
                s.engine.blocked_count(),
                s.engine.enabled(),
                s.engine.debounce_ms(),
                is_autostart_enabled(&s.exe_path),
            )
        })
    });

    let (blocked, enabled, cur_ms, autostart) = match snapshot {
        Some(v) => v,
        None => return,
    };

    unsafe {
        let menu = CreatePopupMenu();
        let sub = CreatePopupMenu();
        if menu.is_null() || sub.is_null() {
            if !menu.is_null() {
                DestroyMenu(menu);
            }
            if !sub.is_null() {
                DestroyMenu(sub);
            }
            return;
        }

        let status_w = to_wide(&format!("Blocked double-clicks: {}", blocked));
        AppendMenuW(menu, MF_STRING | MF_GRAYED | MF_DISABLED, IDM_STATUS, status_w.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let en_w = to_wide("Enabled");
        let en_flags = MF_STRING | if enabled { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(menu, en_flags, IDM_TOGGLE_ENABLED, en_w.as_ptr());

        for (idx, &preset_ms) in PRESETS_MS.iter().enumerate() {
            let label = if preset_ms == 500 {
                "500 ms (0.5 s)".to_string()
            } else {
                format!("{} ms", preset_ms)
            };
            let lw = to_wide(&label);
            let flags = MF_STRING | if preset_ms == cur_ms { MF_CHECKED } else { MF_UNCHECKED };
            AppendMenuW(sub, flags, IDM_PRESET_BASE + idx, lw.as_ptr());
        }
        let deb_w = to_wide("Debounce Time");
        AppendMenuW(menu, MF_POPUP, sub as usize, deb_w.as_ptr());

        let reset_w = to_wide("Reset Counter");
        AppendMenuW(menu, MF_STRING, IDM_RESET_COUNTER, reset_w.as_ptr());

        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let start_w = to_wide("Start with Windows");
        let start_flags = MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(menu, start_flags, IDM_TOGGLE_STARTUP, start_w.as_ptr());

        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let exit_w = to_wide("Exit");
        AppendMenuW(menu, MF_STRING, IDM_EXIT, exit_w.as_ptr());

        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(menu);
    }
}

fn handle_command(hwnd: HWND, cmd: usize) {
    if cmd == IDM_EXIT {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        return;
    }

    APP_STATE.with(|cell| {
        if let Ok(mut opt) = cell.try_borrow_mut() {
            if let Some(ref mut state) = *opt {
                if cmd == IDM_TOGGLE_ENABLED {
                    let next = !state.engine.enabled();
                    state.engine.set_enabled(next);
                    save_config(state);
                    update_tray(state, true);
                } else if cmd == IDM_RESET_COUNTER {
                    state.engine.reset_counter();
                    update_tray(state, true);
                } else if cmd == IDM_TOGGLE_STARTUP {
                    let next = !is_autostart_enabled(&state.exe_path);
                    set_autostart(next, &state.exe_path);
                } else if cmd >= IDM_PRESET_BASE && cmd < IDM_PRESET_BASE + PRESETS_MS.len() {
                    let new_ms = PRESETS_MS[cmd - IDM_PRESET_BASE];
                    state.engine.set_debounce_ms(new_ms);
                    save_config(state);
                    update_tray(state, true);
                }
            }
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let ev = (l_param as usize) as UINT;
            if ev == WM_RBUTTONUP {
                show_context_menu(hwnd);
            } else if ev == WM_LBUTTONDBLCLK {
                handle_command(hwnd, IDM_TOGGLE_ENABLED);
            }
            0
        }
        WM_TIMER => {
            if w_param == TIMER_REFRESH_ID {
                APP_STATE.with(|cell| {
                    if let Ok(mut opt) = cell.try_borrow_mut() {
                        if let Some(ref mut state) = *opt {
                            update_tray(state, false);
                        }
                    }
                });
            }
            0
        }
        WM_COMMAND => {
            handle_command(hwnd, w_param & 0xFFFF);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_REFRESH_ID);
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(mut state) = opt.take() {
                        if !state.hook.is_null() {
                            UnhookWindowsHookEx(state.hook);
                            state.hook = null_mut();
                        }
                        remove_tray(&mut state);
                        if !state.icon_on.is_null() {
                            DestroyIcon(state.icon_on);
                        }
                        if !state.icon_off.is_null() {
                            DestroyIcon(state.icon_off);
                        }
                    }
                }
            });
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn show_error(msg: &str) {
    let title_w = to_wide("Mouse Debouncer Error");
    let msg_w = to_wide(msg);
    unsafe {
        MessageBoxW(null_mut(), msg_w.as_ptr(), title_w.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

fn run_app(args: Args) -> i32 {
    unsafe {
        SetProcessDPIAware();
    }

    let mut mutex_handle: HANDLE = null_mut();
    if args.use_mutex {
        let mutex_w = to_wide(SINGLE_INSTANCE_MUTEX);
        unsafe {
            mutex_handle = CreateMutexW(null(), TRUE, mutex_w.as_ptr());
            if mutex_handle.is_null() {
                if args.show_tray {
                    show_error("Failed to create single-instance mutex.");
                }
                return 1;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(mutex_handle);
                return 0;
            }
        }
    }

    let config_path = AppConfig::default_path();
    let defaults = AppConfig {
        debounce_ms: DEFAULT_DEBOUNCE_MS,
        enabled: true,
    };
    let mut cfg = AppConfig::load_from(&config_path, defaults);
    if let Some(ms) = args.override_ms {
        cfg.debounce_ms = ms;
    } else if !config_path.exists() {
        let _ = cfg.save_to(&config_path);
    }

    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("MouseDebouncer.exe"));
    let h_instance = unsafe { GetModuleHandleW(null()) };

    let class_w = to_wide(HOOK_WND_CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: h_instance,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW as *const u16) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_w.as_ptr(),
        hIconSm: null_mut(),
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let title_w = to_wide(APP_NAME);
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        if !mutex_handle.is_null() {
            unsafe {
                ReleaseMutex(mutex_handle);
                CloseHandle(mutex_handle);
            }
        }
        if args.show_tray {
            show_error("Failed to create message window.");
        }
        return 1;
    }

    let (icon_on, icon_off) = if args.show_tray {
        let bgra_on = render_badge_bgra(32, (34, 197, 94));
        let bgra_off = render_badge_bgra(32, (148, 163, 184));
        (
            create_hicon_from_bgra(32, &bgra_on),
            create_hicon_from_bgra(32, &bgra_off),
        )
    } else {
        (null_mut(), null_mut())
    };

    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), h_instance, 0) };
    if hook.is_null() {
        let err = unsafe { GetLastError() };
        unsafe {
            if !icon_on.is_null() {
                DestroyIcon(icon_on);
            }
            if !icon_off.is_null() {
                DestroyIcon(icon_off);
            }
            DestroyWindow(hwnd);
            if !mutex_handle.is_null() {
                ReleaseMutex(mutex_handle);
                CloseHandle(mutex_handle);
            }
        }
        if args.show_tray {
            show_error(&format!("Failed to install WH_MOUSE_LL hook (error {}).", err));
        }
        return 1;
    }

    let state = AppState {
        engine: DebounceEngine::new(cfg.debounce_ms, cfg.enabled),
        qpc_freq: qpc_frequency(),
        debounce_injected: args.debounce_injected,
        show_tray: args.show_tray,
        hook,
        hwnd,
        icon_on,
        icon_off,
        tray_added: false,
        config_path,
        exe_path,
        last_blocked: u64::MAX,
        last_ms: 0,
        last_enabled: false,
    };

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });

    if args.show_tray {
        APP_STATE.with(|cell| {
            if let Ok(mut opt) = cell.try_borrow_mut() {
                if let Some(ref mut st) = *opt {
                    update_tray(st, true);
                }
            }
        });
        unsafe {
            SetTimer(hwnd, TIMER_REFRESH_ID, 500, null());
        }
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Ensure cleanup if loop exited unexpectedly
    APP_STATE.with(|cell| {
        if let Ok(mut opt) = cell.try_borrow_mut() {
            if let Some(mut st) = opt.take() {
                if !st.hook.is_null() {
                    unsafe {
                        UnhookWindowsHookEx(st.hook);
                    }
                    st.hook = null_mut();
                }
                remove_tray(&mut st);
                if !st.icon_on.is_null() {
                    unsafe {
                        DestroyIcon(st.icon_on);
                    }
                }
                if !st.icon_off.is_null() {
                    unsafe {
                        DestroyIcon(st.icon_off);
                    }
                }
            }
        }
    });

    if !mutex_handle.is_null() {
        unsafe {
            ReleaseMutex(mutex_handle);
            CloseHandle(mutex_handle);
        }
    }
    let _ = null_mut::<c_void>();
    0
}

fn main() {
    let args = parse_args();
    let code = if args.self_test {
        run_self_tests()
    } else {
        run_app(args)
    };
    std::process::exit(code);
}
