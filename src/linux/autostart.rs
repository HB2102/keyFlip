//! "Start with the desktop": an entry in `~/.config/autostart`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::xdg_base;

fn entry_path() -> PathBuf {
    xdg_base("XDG_CONFIG_HOME", ".config").join("autostart/keyflip.desktop")
}

pub fn is_enabled() -> bool {
    fs::read_to_string(entry_path()).is_ok_and(|entry| entry_is_enabled(&entry))
}

/// True if the entry starts a program that no longer exists.
pub fn is_stale() -> bool {
    fs::read_to_string(entry_path())
        .is_ok_and(|entry| entry_is_enabled(&entry) && entry_exe(&entry).is_some_and(|exe| !exe.exists()))
}

pub fn set(enabled: bool) -> Result<(), String> {
    let path = entry_path();
    if !enabled {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&path, entry(&exe)).map_err(|e| e.to_string())
}

fn entry(exe: &Path) -> String {
    // The format wants these escaped inside quotes.
    let mut quoted = String::new();
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.push_str("\\\\"),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(c);
        if c == '\\' {
            quoted.push(c);
        }
    }
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=KeyFlip\n\
         Comment=Fix text typed in the wrong keyboard layout\n\
         Exec=\"{quoted}\" --autostart\n\
         Icon=keyflip\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// Desktop settings tools switch entries off with one of these lines.
fn entry_is_enabled(entry: &str) -> bool {
    !entry.lines().any(|line| {
        let line = line.replace(' ', "").to_lowercase();
        line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
    })
}

/// The program of an entry written by [`entry`]; `None` for unusual paths.
fn entry_exe(entry: &str) -> Option<PathBuf> {
    let exec = entry.lines().find_map(|line| line.strip_prefix("Exec=\""))?;
    let (exe, _) = exec.split_once('"')?;
    (!exe.contains('\\')).then(|| PathBuf::from(exe.replace("%%", "%")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries() {
        let text = entry(Path::new("/home/a b/100%/keyflip"));
        assert!(text.contains("\nExec=\"/home/a b/100%%/keyflip\" --autostart\n"));
        assert_eq!(entry_exe(&text), Some(PathBuf::from("/home/a b/100%/keyflip")));
        assert!(entry_is_enabled(&text));
        assert!(!entry_is_enabled(&format!("{text}Hidden=true\n")));
        assert!(!entry_is_enabled("X-GNOME-Autostart-enabled=false"));
        assert!(entry(Path::new("/a$b")).contains("\"/a\\\\$b\""));
    }
}
