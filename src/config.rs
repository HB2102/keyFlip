//! Settings: `%APPDATA%\KeyFlip\config.toml` on Windows,
//! `~/.config/keyflip/config.toml` on Linux.
//!
//! A missing file is created with defaults and comments. A broken file never
//! stops the app: the error is logged and the defaults are used.

use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

use crate::hotkey::DEFAULT_HOTKEY;
use crate::log;

/// What to do when the hotkey is pressed with nothing selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoSelection {
    /// Select the word before the cursor and convert it.
    LastWord,
    /// Do nothing.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    pub no_selection: NoSelection,
    pub switch_layout: bool,
    pub disable_in_fullscreen: bool,
    pub excluded_apps: Vec<String>,
    /// KLID override (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub english_layout: Option<String>,
    /// KLID override (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub persian_layout: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: DEFAULT_HOTKEY.to_string(),
            no_selection: NoSelection::LastWord,
            switch_layout: true,
            disable_in_fullscreen: true,
            excluded_apps: Vec::new(),
            english_layout: None,
            persian_layout: None,
        }
    }
}

#[cfg(windows)]
macro_rules! platform_settings {
    () => {
        r#"# Programs where the hotkey is never grabbed, e.g. ["valorant.exe", "cs2.exe"]
excluded_apps = []

# Optional: choose a specific layout when several are installed (KLID strings).
# english_layout = "00000409"   # US
# persian_layout = "00050429"   # Persian (Standard); "00000429" is the legacy Persian layout
"#
    };
}

#[cfg(not(windows))]
macro_rules! platform_settings {
    () => {
        r#"# Programs where the hotkey is never grabbed, e.g. ["cs2", "virt-manager"]
excluded_apps = []
"#
    };
}

/// Written on first run.
pub const DEFAULT_CONFIG_FILE: &str = concat!(
    r#"# KeyFlip settings
# Changes take effect when you open the tray menu or click "Reload settings & layouts".

# Modifiers: Ctrl, Alt, Shift, Win. Key: A-Z, 0-9, F1-F24, Space, Pause, Insert,
# Home, End, PageUp, PageDown, Up, Down, Left, Right, Tab, Enter, ...
hotkey = "Win+Alt+Space"

# What to fix when nothing is selected: "last_word" or "nothing".
no_selection = "last_word"

# Switch the window's keyboard layout to the right language after converting.
switch_layout = true

# Don't grab the hotkey while a fullscreen app or game is in front.
disable_in_fullscreen = true

"#,
    platform_settings!()
);

/// `%APPDATA%\KeyFlip` (falls back to the exe's folder).
#[cfg(windows)]
pub fn dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("KeyFlip");
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(not(windows))]
pub fn dir() -> PathBuf {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

/// KeyFlip's folder below `$var`, or below `~/fallback` if that isn't set.
#[cfg(not(windows))]
pub fn xdg_dir(var: &str, fallback: &str) -> PathBuf {
    xdg_base(var, fallback).join("keyflip")
}

#[cfg(not(windows))]
pub fn xdg_base(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => dir,
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback),
    }
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

/// Parses a config file's text.
pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map_err(|e| e.to_string().trim().replace('\n', " | "))
}

pub struct Loaded {
    pub config: Config,
    /// True if the file did not exist and was just created (first run).
    pub created: bool,
}

/// Loads the config, creating it with defaults if it doesn't exist.
pub fn load() -> Loaded {
    let path = path();
    match fs::read_to_string(&path) {
        Ok(text) => {
            let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text); // Notepad BOM
            let config = parse(text).unwrap_or_else(|e| {
                log!("config error, using defaults: {e}");
                Config::default()
            });
            Loaded { config, created: false }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let _ = fs::create_dir_all(dir());
            let created = match fs::write(&path, DEFAULT_CONFIG_FILE) {
                Ok(()) => {
                    log!("created {}", path.display());
                    true
                }
                Err(e) => {
                    log!("cannot create {}: {e}", path.display());
                    false
                }
            };
            Loaded { config: Config::default(), created }
        }
        Err(e) => {
            log!("cannot read {}: {e}; using defaults", path.display());
            Loaded { config: Config::default(), created: false }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_defaults() {
        assert_eq!(parse(DEFAULT_CONFIG_FILE).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_uses_defaults_for_the_rest() {
        let c = parse("hotkey = \"Win+F9\"\nexcluded_apps = [\"cs2.exe\"]").unwrap();
        assert_eq!(c.hotkey, "Win+F9");
        assert_eq!(c.excluded_apps, vec!["cs2.exe"]);
        assert!(c.switch_layout);
        assert_eq!(c.no_selection, NoSelection::LastWord);
    }

    #[test]
    fn options_parse() {
        let c = parse(
            "no_selection = \"nothing\"\nswitch_layout = false\npersian_layout = \"00000429\"",
        )
        .unwrap();
        assert_eq!(c.no_selection, NoSelection::Nothing);
        assert!(!c.switch_layout);
        assert_eq!(c.persian_layout.as_deref(), Some("00000429"));
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(parse("hotkey = ").is_err());
        assert!(parse("switch_layout = \"yes\"").is_err());
        assert!(parse("no_selection = \"everything\"").is_err());
    }
}
