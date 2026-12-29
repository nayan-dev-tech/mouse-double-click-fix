pub mod config;
pub mod debounce;
pub mod icon;
pub mod win32;

pub const APP_NAME: &str = "Mouse Debouncer";
pub const APP_VERSION: &str = "1.0.0";
pub const APP_EXE_NAME: &str = "MouseDebouncer.exe";
pub const UNINSTALL_EXE_NAME: &str = "uninstall.exe";
pub const RUN_VALUE_NAME: &str = "MouseDebouncer";
pub const UNINSTALL_KEY_NAME: &str = "MouseDebouncer";
pub const DEFAULT_DEBOUNCE_MS: u32 = 500;
pub const PRESETS_MS: &[u32] = &[80, 120, 150, 200, 300, 500, 750];
pub const HOOK_WND_CLASS: &str = "MouseDebouncerMsgWindow_v1";
pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\MouseDebouncer_SingleInstance_v1";
