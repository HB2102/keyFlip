//! Hotkey strings (`"Ctrl+Alt+Space"`) and global hotkey registration.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;

const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_LWIN: u16 = 0x5B;
const VK_RWIN: u16 = 0x5C;

/// The id passed to `RegisterHotKey`.
pub const HOTKEY_ID: i32 = 1;

pub const DEFAULT_HOTKEY: &str = "Win+Alt+Space";

/// A parsed hotkey: `MOD_*` flags plus a virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u16,
}

impl Hotkey {
    /// Parses strings such as `"Ctrl+Alt+Space"`, `"win + shift + f"` or `"F9"`.
    /// Exactly one non-modifier key is required.
    pub fn parse(text: &str) -> Result<Hotkey, String> {
        let mut modifiers = 0;
        let mut vk = None;
        for raw in text.split('+') {
            let part = raw.trim();
            if part.is_empty() {
                // "Ctrl++" means Ctrl and the '+' key ('=' on US keyboards).
                if text.contains("++") && vk.is_none() {
                    vk = Some(0xBB);
                    continue;
                }
                return Err(format!("empty key name in hotkey \"{text}\""));
            }
            let lower = part.to_ascii_lowercase();
            let modifier = match lower.as_str() {
                "ctrl" | "control" => Some(MOD_CONTROL),
                "alt" => Some(MOD_ALT),
                "shift" => Some(MOD_SHIFT),
                "win" | "windows" | "super" | "meta" => Some(MOD_WIN),
                _ => None,
            };
            if let Some(m) = modifier {
                modifiers |= m;
                continue;
            }
            if vk.is_some() {
                return Err(format!("hotkey \"{text}\" has more than one key"));
            }
            vk = Some(key_from_name(&lower).ok_or_else(|| format!("unknown key \"{part}\""))?);
        }
        let vk = vk.ok_or_else(|| format!("hotkey \"{text}\" has no key"))?;
        Ok(Hotkey { modifiers, vk })
    }

    /// Normalised display form, e.g. `"Win+Alt+Space"`.
    pub fn display(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (flag, name) in [
            (MOD_WIN, "Win"),
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
        ] {
            if self.modifiers & flag != 0 {
                parts.push(name.to_string());
            }
        }
        parts.push(key_name(self.vk));
        parts.join("+")
    }

    /// Virtual keys that must be released before simulating input:
    /// every modifier of the hotkey plus the key itself.
    pub fn keys_to_release(&self) -> Vec<u16> {
        let mut keys = Vec::new();
        if self.modifiers & MOD_CONTROL != 0 {
            keys.push(VK_CONTROL);
        }
        if self.modifiers & MOD_ALT != 0 {
            keys.push(VK_MENU);
        }
        if self.modifiers & MOD_SHIFT != 0 {
            keys.push(VK_SHIFT);
        }
        if self.modifiers & MOD_WIN != 0 {
            keys.push(VK_LWIN);
            keys.push(VK_RWIN);
        }
        keys.push(self.vk);
        keys
    }
}

/// Registers the hotkey for `hwnd`. Returns false if another app owns it.
pub fn register(hwnd: HWND, hotkey: &Hotkey) -> bool {
    let mods = HOT_KEY_MODIFIERS(hotkey.modifiers | MOD_NOREPEAT);
    unsafe { RegisterHotKey(Some(hwnd), HOTKEY_ID, mods, hotkey.vk as u32).is_ok() }
}

pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
    }
}

/// Named keys. Letters and digits are handled separately.
const NAMED_KEYS: &[(&str, u16)] = &[
    ("space", 0x20),
    ("pause", 0x13),
    ("break", 0x13),
    ("capslock", 0x14),
    ("esc", 0x1B),
    ("escape", 0x1B),
    ("pageup", 0x21),
    ("pgup", 0x21),
    ("pagedown", 0x22),
    ("pgdn", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("printscreen", 0x2C),
    ("prtsc", 0x2C),
    ("insert", 0x2D),
    ("ins", 0x2D),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("backspace", 0x08),
    ("tab", 0x09),
    ("enter", 0x0D),
    ("return", 0x0D),
    ("scrolllock", 0x91),
    ("numlock", 0x90),
    ("apps", 0x5D),
    ("menu", 0x5D),
    ("multiply", 0x6A),
    ("add", 0x6B),
    ("subtract", 0x6D),
    ("decimal", 0x6E),
    ("divide", 0x6F),
    (";", 0xBA),
    ("=", 0xBB),
    (",", 0xBC),
    ("-", 0xBD),
    (".", 0xBE),
    ("/", 0xBF),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
];

fn key_from_name(lower: &str) -> Option<u16> {
    let bytes = lower.as_bytes();
    if bytes.len() == 1 {
        let c = bytes[0];
        if c.is_ascii_lowercase() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    if let Some(n) = lower
        .strip_prefix("numpad")
        .or_else(|| lower.strip_prefix("num"))
        .and_then(|n| n.parse::<u16>().ok())
    {
        if n <= 9 {
            return Some(0x60 + n);
        }
    }
    NAMED_KEYS.iter().find(|(name, _)| *name == lower).map(|&(_, vk)| vk)
}

fn key_name(vk: u16) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        _ => NAMED_KEYS
            .iter()
            .find(|&&(_, v)| v == vk)
            .map(|(name, _)| {
                let mut s = name.to_string();
                if let Some(first) = s.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                s
            })
            .unwrap_or_else(|| format!("VK{vk:#04X}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default() {
        let hk = Hotkey::parse(DEFAULT_HOTKEY).unwrap();
        assert_eq!(hk.modifiers, MOD_WIN | MOD_ALT);
        assert_eq!(hk.vk, 0x20);
        assert_eq!(hk.display(), "Win+Alt+Space");
        assert_eq!(Hotkey::parse("Ctrl+Alt+Space").unwrap().display(), "Ctrl+Alt+Space");
    }

    #[test]
    fn parses_variants() {
        assert_eq!(Hotkey::parse("win + shift + f").unwrap().display(), "Win+Shift+F");
        assert_eq!(Hotkey::parse("F9").unwrap().vk, 0x78);
        assert_eq!(Hotkey::parse("Ctrl+F24").unwrap().vk, 0x87);
        assert_eq!(Hotkey::parse("alt+pause").unwrap().display(), "Alt+Pause");
        assert_eq!(Hotkey::parse("Ctrl+7").unwrap().vk, 0x37);
        assert_eq!(Hotkey::parse("Ctrl+`").unwrap().vk, 0xC0);
        assert_eq!(Hotkey::parse("Ctrl+Numpad5").unwrap().vk, 0x65);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Hotkey::parse("").is_err());
        assert!(Hotkey::parse("Ctrl+Alt").is_err());
        assert!(Hotkey::parse("Ctrl+A+B").is_err());
        assert!(Hotkey::parse("Ctrl+Banana").is_err());
        assert!(Hotkey::parse("Ctrl+F25").is_err());
    }

    #[test]
    fn keys_to_release_include_key() {
        let hk = Hotkey::parse("Ctrl+Alt+Space").unwrap();
        assert_eq!(hk.keys_to_release(), vec![VK_CONTROL, VK_MENU, 0x20]);
    }
}
