//! Settings (`%APPDATA%\KeyFlip\config.toml`).

use serde::Deserialize;

use crate::hotkey::DEFAULT_HOTKEY;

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
    pub english_layout: Option<String>,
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
