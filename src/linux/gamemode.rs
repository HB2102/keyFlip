//! Which window is in front, and whether KeyFlip should leave it alone.

use x11rb::protocol::xproto::{AtomEnum, Window};
use x11rb::NONE;

use super::x11::X;
use crate::config::Config;

/// The focused top-level window, as reported by the window manager.
pub fn active_window(x: &X) -> Window {
    x.property32(x.root, x.atoms._NET_ACTIVE_WINDOW).first().copied().unwrap_or(NONE)
}

/// Why the hotkey should be released while `window` is in front, if it should.
pub fn reason_to_yield(x: &X, window: Window, config: &Config) -> Option<String> {
    if window == NONE {
        return None;
    }
    let names = app_names(x, window);
    if let Some(app) = config.excluded_apps.iter().find(|app| names.iter().any(|n| same_app(n, app))) {
        return Some(format!("{app} is in excluded_apps"));
    }
    let state = x.property32(window, x.atoms._NET_WM_STATE);
    if config.disable_in_fullscreen && state.contains(&x.atoms._NET_WM_STATE_FULLSCREEN) {
        return Some("fullscreen window".into());
    }
    None
}

/// In a terminal, Ctrl+C stops the running program instead of copying, and
/// pasting doesn't replace the selection.
pub fn is_terminal(x: &X, window: Window) -> bool {
    window != NONE && class_names(x, window).iter().any(|name| is_terminal_class(name))
}

fn is_terminal_class(name: &str) -> bool {
    const WITHOUT_TERM: &[&str] = &[
        "konsole",
        "org.kde.konsole",
        "yakuake",
        "kitty",
        "alacritty",
        "st",
        "st-256color",
        "tilix",
        "tilda",
        "guake",
        "ptyxis",
        "kgx",
        "org.gnome.console",
        "com.mitchellh.ghostty",
        "ghostty",
        "tabby",
    ];
    let name = name.to_lowercase();
    name.contains("term") || name.contains("rxvt") || WITHOUT_TERM.contains(&name.as_str())
}

fn same_app(name: &str, configured: &str) -> bool {
    // Windows games running in Wine or Proton may be listed with ".exe".
    let simple = |s: &str| s.trim().to_lowercase().trim_end_matches(".exe").to_string();
    simple(name) == simple(configured)
}

/// The window's class names and its program's name.
fn app_names(x: &X, window: Window) -> Vec<String> {
    let mut names = class_names(x, window);
    if let Some(pid) = x.property32(window, x.atoms._NET_WM_PID).first() {
        if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) {
            names.extend(exe.file_name().map(|n| n.to_string_lossy().into_owned()));
        }
    }
    names
}

/// WM_CLASS holds two names, each followed by a zero byte.
fn class_names(x: &X, window: Window) -> Vec<String> {
    x.property8(window, AtomEnum::WM_CLASS.into())
        .split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_terminals() {
        for name in ["Gnome-terminal", "XTerm", "konsole", "URxvt", "kitty", "Alacritty", "st-256color"] {
            assert!(is_terminal_class(name), "{name}");
        }
        for name in ["firefox", "Code", "TelegramDesktop", "libreoffice-writer", "steam"] {
            assert!(!is_terminal_class(name), "{name}");
        }
    }

    #[test]
    fn compares_app_names() {
        assert!(same_app("CS2", "cs2"));
        assert!(same_app("game.exe", "Game"));
        assert!(!same_app("code", "codium"));
    }
}
