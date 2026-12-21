//! GNOME on Wayland. Apps can't register hotkeys, press keys or switch the
//! layout there, so KeyFlip
//!
//! - adds its hotkey to GNOME's custom shortcuts, where it runs `keyflip --flip`;
//! - presses keys with a virtual keyboard (uinput);
//! - switches the layout by pressing GNOME's own shortcut for that.
//!
//! The clipboard goes through XWayland, which GNOME keeps in sync.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::clipboard::Clipboard;
use super::desktop::Input;
use super::keyboard::Keyboard;
use super::uinput::{
    VirtualKeyboard, KEY_C, KEY_F18, KEY_HOME, KEY_INSERT, KEY_LEFT, KEY_LEFTALT,
    KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_V,
};
use crate::convert::{Direction, Mapping};
use crate::hotkey::{Hotkey, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use crate::log;

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const FLIP_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/keyflip/";
const RELEASED_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/keyflip-released/";

/// How long the user may keep holding the hotkey before we give up.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(1500);
const RELEASE_INTERVAL: Duration = Duration::from_millis(60);

/// How long to wait for a copy of the user's selection. The second attempt is for
/// the case that GNOME or the app has missed the first.
const COPY_TIMEOUTS: &[Duration] = &[Duration::from_millis(200), Duration::from_millis(250)];

/// How long GNOME may take to notice that the clipboard has changed.
const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(500);
/// How long GNOME may take to switch the layout.
const SWITCH_TIMEOUT: Duration = Duration::from_millis(500);
/// More words than the last one can have in GNOME's eyes ("o,fd" has two).
const SEARCH_WORDS: usize = 20;

/// An entry of GNOME's input source list, e.g. `("xkb", "ir")`.
type Source = (String, String);

pub struct Gnome {
    keyboard: VirtualKeyboard,
    /// The user's input sources at the start of the flip, the active one first.
    sources: Vec<Source>,
    /// The user is in GNOME's overview, so the text is in its search box.
    searching: bool,
}

impl Gnome {
    pub fn new() -> Result<Gnome, String> {
        let keyboard = VirtualKeyboard::new().map_err(|e| {
            format!(
                "KeyFlip is not allowed to press keys on Wayland (/dev/uinput: {e}). \
                 Install the .deb package or run install.sh again, then log out and back in."
            )
        })?;
        Ok(Gnome { keyboard, sources: Vec::new(), searching: false })
    }

    /// Adds the hotkey to GNOME's shortcuts. Returns false if that failed.
    pub fn add_shortcuts(&self, hotkey: &Hotkey) -> bool {
        let (Some(binding), Ok(exe)) = (accelerator(hotkey), std::env::current_exe()) else {
            return false;
        };
        let exe = format!("'{}'", exe.to_string_lossy().replace('\'', r"'\''"));
        let added = add_shortcut(FLIP_PATH, "KeyFlip", &format!("{exe} --flip"), &binding)
            && add_shortcut(
                RELEASED_PATH,
                "KeyFlip (internal)",
                &format!("{exe} --released"),
                "XF86Launch9",
            );
        let mut paths = shortcut_paths();
        for path in [FLIP_PATH, RELEASED_PATH] {
            if !paths.iter().any(|p| p == path) {
                paths.push(path.into());
            }
        }
        added && set_shortcut_paths(&paths)
    }

    pub fn remove_shortcuts(&self) {
        let mut paths = shortcut_paths();
        paths.retain(|p| p != FLIP_PATH && p != RELEASED_PATH);
        set_shortcut_paths(&paths);
        for path in [FLIP_PATH, RELEASED_PATH] {
            gsettings(&["reset-recursively", &format!("{MEDIA_KEYS}.custom-keybinding:{path}")]);
        }
    }

    /// The most recently used layout for text converted in this direction.
    fn target(&self, dir: Direction) -> Option<Source> {
        let wanted: fn(&Source) -> bool = match dir {
            Direction::EnToFa => is_persian,
            Direction::FaToEn => is_english,
        };
        self.sources.iter().find(|s| wanted(s)).cloned()
    }

    /// Switches to `target`, given the current order of the input sources.
    fn switch_to(&mut self, target: Option<Source>, recent: &[Source]) -> Result<(), String> {
        let Some(presses) = target.and_then(|t| recent.iter().position(|s| *s == t)) else {
            return Err("the other layout is not in GNOME's keyboard settings".into());
        };
        if presses == 0 {
            return Ok(()); // already active
        }
        let shortcuts = gsettings(&["get", "org.gnome.desktop.wm.keybindings", "switch-input-source"]);
        let (modifiers, key) = quoted_strings(&shortcuts.unwrap_or_default())
            .iter()
            .find_map(|s| parse_accelerator(s))
            .ok_or("GNOME has no usable shortcut for switching the layout")?;
        // As with Alt+Tab, each press goes one step back in the recent list.
        self.keyboard.chord(&modifiers, key, presses)
    }

    /// GNOME's search box knows Ctrl+C and Ctrl+V only with a Latin layout.
    fn use_english(&mut self) {
        let english = self.target(Direction::FaToEn);
        let recent = self.sources.clone();
        if let Err(e) = self.switch_to(english.clone(), &recent) {
            log!("could not switch to English for copying: {e}");
            return;
        }
        let deadline = Instant::now() + SWITCH_TIMEOUT;
        while recent_sources().first() != english.as_ref() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Input for Gnome {
    /// Wayland doesn't tell which keys are down. But GNOME runs the shortcut
    /// of a key without modifiers only when no modifier is held, so we press
    /// such a key until its shortcut reports back.
    fn wait_for_release(&mut self, clipboard: &mut Clipboard) -> bool {
        let deadline = Instant::now() + RELEASE_TIMEOUT;
        while Instant::now() < deadline {
            if self.keyboard.chord(&[], KEY_F18, 1).is_err() {
                return false;
            }
            if clipboard.wait_for_command(super::Command::Released as u32, RELEASE_INTERVAL) {
                self.sources = recent_sources();
                self.searching = overview_active();
                if self.searching && self.persian_active() {
                    self.use_english();
                }
                return true;
            }
        }
        false
    }

    /// Ctrl+Insert instead of Ctrl+C: we can't tell whether the window is a
    /// terminal, where Ctrl+C would stop the running program. In the overview it
    /// isn't, and GNOME's search box doesn't know Ctrl+Insert.
    fn copy(&mut self) -> Result<(), String> {
        let key = if self.searching { KEY_C } else { KEY_INSERT };
        self.keyboard.chord(&[KEY_LEFTCTRL], key, 1)
    }

    fn copy_timeouts(&self) -> &'static [Duration] {
        COPY_TIMEOUTS
    }

    /// Not Shift+Insert: terminals and some editors paste the selection then.
    fn paste(&mut self) -> Result<(), String> {
        self.keyboard.chord(&[KEY_LEFTCTRL], KEY_V, 1)
    }

    /// Wayland apps get the clipboard from GNOME, which hears of ours a little
    /// later. It then fetches the text itself, to keep it if we should exit.
    fn wait_for_clipboard(&self, clipboard: &mut Clipboard) {
        clipboard.wait_for_fetch(CLIPBOARD_TIMEOUT);
    }

    fn select_to_line_start(&mut self) -> Result<(), String> {
        if self.searching {
            // Home goes to the left end there, which is the wrong one in Persian.
            return self.keyboard.chord(&[KEY_LEFTCTRL, KEY_LEFTSHIFT], KEY_LEFT, SEARCH_WORDS);
        }
        self.keyboard.chord(&[KEY_LEFTSHIFT], KEY_HOME, 1)
    }

    fn shrink_selection(&mut self, chars: usize) -> Result<(), String> {
        self.keyboard.chord(&[KEY_LEFTSHIFT], KEY_RIGHT, chars)
    }

    fn mapping(&self, keyboard: &Keyboard) -> Mapping {
        let persian = self.sources.iter().find(|s| is_persian(s));
        keyboard.mapping_of_variant(persian.is_some_and(|(_, id)| id == "ir+winkeys"))
    }

    fn persian_active(&self) -> bool {
        self.sources.first().is_some_and(is_persian)
    }

    fn finish(&mut self, switch: Option<Direction>) {
        let target = match switch {
            Some(dir) => self.target(dir),
            // Undo `use_english`.
            None if self.searching && self.persian_active() => self.sources.first().cloned(),
            None => return,
        };
        let recent = if self.searching { recent_sources() } else { self.sources.clone() };
        if let Err(e) = self.switch_to(target, &recent) {
            log!("could not switch the keyboard layout: {e}");
        }
    }
}

// ---- GNOME's settings ----

fn gsettings(args: &[&str]) -> Option<String> {
    let output = Command::new("gsettings").args(args).stderr(Stdio::null()).output();
    match output {
        Ok(o) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(o) => {
            log!("gsettings {} failed ({})", args.first().unwrap_or(&""), o.status);
            None
        }
        Err(e) => {
            log!("cannot run gsettings: {e}");
            None
        }
    }
}

/// Whether GNOME's overview with its search box is open.
fn overview_active() -> bool {
    let output = Command::new("gdbus")
        .args(["call", "--session", "--timeout", "1"])
        .args(["--dest", "org.gnome.Shell", "--object-path", "/org/gnome/Shell"])
        .args(["--method", "org.freedesktop.DBus.Properties.Get", "org.gnome.Shell", "OverviewActive"])
        .stderr(Stdio::null())
        .output();
    output.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
}

fn add_shortcut(path: &str, name: &str, command: &str, binding: &str) -> bool {
    let schema = format!("{MEDIA_KEYS}.custom-keybinding:{path}");
    [("name", name), ("command", command), ("binding", binding)]
        .iter()
        .all(|(key, value)| gsettings(&["set", &schema, key, &quote(value)]).is_some())
}

fn shortcut_paths() -> Vec<String> {
    quoted_strings(&gsettings(&["get", MEDIA_KEYS, "custom-keybindings"]).unwrap_or_default())
}

fn set_shortcut_paths(paths: &[String]) -> bool {
    let list: Vec<String> = paths.iter().map(|p| quote(p)).collect();
    gsettings(&["set", MEDIA_KEYS, "custom-keybindings", &format!("[{}]", list.join(", "))]).is_some()
}

/// The user's input sources, the active one first.
fn recent_sources() -> Vec<Source> {
    let read = |key| {
        parse_sources(&gsettings(&["get", "org.gnome.desktop.input-sources", key]).unwrap_or_default())
    };
    by_recent_use(read("sources"), read("mru-sources"))
}

/// GNOME's list of recent sources may be empty or mention removed ones.
fn by_recent_use(sources: Vec<Source>, recent: Vec<Source>) -> Vec<Source> {
    let mut result: Vec<Source> = recent.into_iter().filter(|s| sources.contains(s)).collect();
    for source in sources {
        if !result.contains(&source) {
            result.push(source);
        }
    }
    result
}

fn is_persian((kind, id): &Source) -> bool {
    kind == "xkb" && matches!(id.as_str(), "ir" | "ir+pes" | "ir+pes_keypad" | "ir+winkeys")
}

fn is_english((kind, id): &Source) -> bool {
    let layout = id.split('+').next().unwrap_or_default();
    kind == "xkb" && matches!(layout, "us" | "gb" | "au" | "nz" | "za" | "ie")
}

// ---- GVariant text ----

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The strings in a value such as `['a', 'b']` or `[('a', 'b')]`.
fn quoted_strings(value: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut chars = value.chars();
    while let Some(open) = chars.by_ref().find(|c| matches!(c, '\'' | '"')) {
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => text.extend(chars.next()),
                _ if c == open => break,
                _ => text.push(c),
            }
        }
        strings.push(text);
    }
    strings
}

fn parse_sources(value: &str) -> Vec<Source> {
    quoted_strings(value).as_chunks::<2>().0.iter().map(|[kind, id]| (kind.clone(), id.clone())).collect()
}

// ---- Shortcut names such as "<Super><Alt>space" ----

fn accelerator(hotkey: &Hotkey) -> Option<String> {
    let mut text = String::new();
    for (flag, name) in
        [(MOD_WIN, "<Super>"), (MOD_CONTROL, "<Control>"), (MOD_ALT, "<Alt>"), (MOD_SHIFT, "<Shift>")]
    {
        if hotkey.modifiers & flag != 0 {
            text.push_str(name);
        }
    }
    let vk = hotkey.vk;
    let name = match vk {
        0x41..=0x5A => return Some(text + &((vk as u8 + 0x20) as char).to_string()),
        0x30..=0x39 => return Some(text + &(vk as u8 as char).to_string()),
        0x70..=0x87 => return Some(format!("{text}F{}", vk - 0x70 + 1)),
        0x60..=0x69 => return Some(format!("{text}KP_{}", vk - 0x60)),
        0x08 => "BackSpace",
        0x09 => "Tab",
        0x0D => "Return",
        0x13 => "Pause",
        0x14 => "Caps_Lock",
        0x1B => "Escape",
        0x20 => "space",
        0x21 => "Page_Up",
        0x22 => "Page_Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5D => "Menu",
        0x6A => "KP_Multiply",
        0x6B => "KP_Add",
        0x6D => "KP_Subtract",
        0x6E => "KP_Decimal",
        0x6F => "KP_Divide",
        0x90 => "Num_Lock",
        0x91 => "Scroll_Lock",
        0xBA => "semicolon",
        0xBB => "equal",
        0xBC => "comma",
        0xBD => "minus",
        0xBE => "period",
        0xBF => "slash",
        0xC0 => "grave",
        0xDB => "bracketleft",
        0xDC => "backslash",
        0xDD => "bracketright",
        0xDE => "apostrophe",
        _ => return None,
    };
    Some(text + name)
}

/// Modifiers and key of a shortcut, if our virtual keyboard has them.
fn parse_accelerator(text: &str) -> Option<(Vec<u16>, u16)> {
    let mut modifiers = Vec::new();
    let mut rest = text;
    while let Some((name, tail)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
        modifiers.push(match name.to_lowercase().as_str() {
            "super" | "mod4" => KEY_LEFTMETA,
            "alt" | "mod1" => KEY_LEFTALT,
            "control" | "ctrl" | "primary" => KEY_LEFTCTRL,
            "shift" => KEY_LEFTSHIFT,
            _ => return None,
        });
        rest = tail;
    }
    let key = match rest {
        "space" => KEY_SPACE,
        "Tab" => KEY_TAB,
        "Shift_L" => KEY_LEFTSHIFT,
        "Alt_L" => KEY_LEFTALT,
        "Control_L" => KEY_LEFTCTRL,
        "Super_L" => KEY_LEFTMETA,
        _ => return None,
    };
    Some((modifiers, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str) -> Source {
        ("xkb".into(), id.into())
    }

    #[test]
    fn reads_settings() {
        assert!(quoted_strings("@as []").is_empty());
        assert_eq!(quoted_strings(r#"['a', "it's", 'b\'c']"#), ["a", "it's", "b'c"]);
        assert_eq!(parse_sources("[('xkb', 'us'), ('xkb', 'ir+pes')]"), [source("us"), source("ir+pes")]);
        assert_eq!(quote(r#"a"b\"#), r#""a\"b\\""#);
    }

    #[test]
    fn orders_sources_by_use() {
        let all = || vec![source("us"), source("de"), source("ir")];
        assert_eq!(by_recent_use(all(), vec![]), all());
        assert_eq!(
            by_recent_use(all(), vec![source("ir"), source("fr"), source("us")]),
            [source("ir"), source("us"), source("de")]
        );
        assert!(is_persian(&source("ir")) && !is_persian(&source("ir+ku")));
        assert!(is_english(&source("us+intl")) && !is_english(&source("de")));
    }

    #[test]
    fn shortcuts() {
        let name = |text: &str| accelerator(&Hotkey::parse(text).unwrap()).unwrap();
        assert_eq!(name("Win+Alt+Space"), "<Super><Alt>space");
        assert_eq!(name("Ctrl+Shift+K"), "<Control><Shift>k");
        assert_eq!(name("Pause"), "Pause");
        assert_eq!(name("Alt+F12"), "<Alt>F12");
        assert_eq!(parse_accelerator("<Super>space"), Some((vec![KEY_LEFTMETA], KEY_SPACE)));
        assert_eq!(parse_accelerator("<Alt>Shift_L"), Some((vec![KEY_LEFTALT], KEY_LEFTSHIFT)));
        assert_eq!(parse_accelerator("XF86Keyboard"), None);
    }
}
