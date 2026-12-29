use crate::debounce::clamp_ms;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppConfig {
    pub debounce_ms: u32,
    pub enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            debounce_ms: crate::DEFAULT_DEBOUNCE_MS,
            enabled: true,
        }
    }
}

impl AppConfig {
    pub fn parse(content: &str, defaults: Self) -> Self {
        let mut cfg = defaults;
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim().to_ascii_lowercase();
                let val = val.trim();
                match key.as_str() {
                    "debounce_ms" => {
                        if let Ok(parsed) = val.parse::<u32>() {
                            cfg.debounce_ms = clamp_ms(parsed);
                        }
                    }
                    "enabled" => {
                        if val.eq_ignore_ascii_case("true") || val == "1" {
                            cfg.enabled = true;
                        } else if val.eq_ignore_ascii_case("false") || val == "0" {
                            cfg.enabled = false;
                        }
                    }
                    _ => {}
                }
            }
        }
        cfg
    }

    pub fn serialize(&self) -> String {
        format!(
            "debounce_ms={}\r\nenabled={}\r\n",
            clamp_ms(self.debounce_ms),
            if self.enabled { "true" } else { "false" }
        )
    }

    pub fn load_from(path: &Path, defaults: Self) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, defaults),
            Err(_) => defaults,
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        fs::write(path, self.serialize())
    }

    pub fn default_path() -> PathBuf {
        let mut dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        dir.push("config.txt");
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_serialize_roundtrip() {
        let original = AppConfig {
            debounce_ms: 200,
            enabled: false,
        };
        let text = original.serialize();
        let parsed = AppConfig::parse(&text, AppConfig::default());
        assert_eq!(parsed, original);
    }

    #[test]
    fn parse_clamps_and_handles_garbage() {
        let text = "# comment\ndebounce_ms = 5\nenabled = maybe\nunknown = foo\n";
        let parsed = AppConfig::parse(text, AppConfig::default());
        assert_eq!(parsed.debounce_ms, 10);
        assert!(parsed.enabled);
    }
}
