//! The keyboard: installed layouts (XKB groups), the global hotkey and
//! simulated key presses (XTEST).

use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ConnectionExt as _, GrabMode, Keycode, Keysym, ModMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use super::x11::{Error, CORE_KEYBOARD, X};
use crate::convert::{Direction, Mapping};
use crate::hotkey::{Hotkey, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

const ALT_L: Keysym = 0xFFE9;
const SUPER_L: Keysym = 0xFFEB;
const NUM_LOCK: Keysym = 0xFF7F;

/// The symbols of one key: `symbols[group][level]`.
struct Key {
    code: Keycode,
    symbols: Vec<Vec<Keysym>>,
}

impl Key {
    fn symbol(&self, group: usize, level: usize) -> Option<Keysym> {
        // Keys such as Enter have one group, which counts for all layouts.
        let group = self.symbols.get(group).or_else(|| self.symbols.first())?;
        group.get(level).copied()
    }

    fn char(&self, group: usize, level: usize) -> Option<char> {
        self.symbol(group, level).and_then(char_of_keysym)
    }
}

/// The keys KeyFlip presses.
#[derive(Clone, Copy)]
pub struct Keys {
    pub control: Keycode,
    pub shift: Keycode,
    pub c: Keycode,
    pub v: Keycode,
    pub home: Keycode,
    pub right: Keycode,
}

pub struct Keyboard {
    keys: Vec<Key>,
    /// Key codes of each of the eight modifiers (Shift, Lock, Control, Mod1-5).
    modifiers: Vec<Vec<Keycode>>,
    pub press: Keys,
    /// Position of the English and Persian layouts in the user's list.
    pub english: Option<u8>,
    pub persian: Option<u8>,
    pub mapping: Mapping,
    /// The mapping was built from the user's layouts.
    dynamic: bool,
}

impl Keyboard {
    pub fn load(x: &X) -> Result<Keyboard, Error> {
        let keys = read_keys(x)?;
        let reply = x.conn.get_modifier_mapping()?.reply()?;
        let per_modifier = reply.keycodes_per_modifier().max(1) as usize;
        let modifiers = reply
            .keycodes
            .chunks(per_modifier)
            .map(|codes| codes.iter().copied().filter(|&c| c != 0).collect())
            .collect();

        // A layout is recognised by its letters.
        let groups = keys.iter().map(|k| k.symbols.len()).max().unwrap_or(0);
        let find = |letters: &str| {
            (0..groups).find(|&g| letters.chars().all(|c| keys.iter().any(|k| k.char(g, 0) == Some(c))))
        };
        let english = find("abcdefghijklmnopqrstuvwxyz");
        let persian = find("پچگکیشسبلاتنم");
        let mapping = match (english, persian) {
            (Some(en), Some(fa)) => dynamic_mapping(&keys, en, fa),
            _ => Mapping::default(),
        };
        // A real Persian layout maps well over 50 keys.
        let dynamic = mapping.len() >= 30;
        let mapping = if dynamic { mapping.with_fallbacks() } else { Mapping::persian_standard() };

        let latin = english.unwrap_or(0);
        let code = |symbol: Keysym, usual: Keycode| {
            keys.iter().find(|k| k.symbol(latin, 0) == Some(symbol)).map_or(usual, |k| k.code)
        };
        let press = Keys {
            control: code(0xFFE3, 37),
            shift: code(0xFFE1, 50),
            c: code('c' as Keysym, 54),
            v: code('v' as Keysym, 55),
            home: code(0xFF50, 110),
            right: code(0xFF53, 114),
        };
        Ok(Keyboard {
            keys,
            modifiers,
            press,
            english: english.map(|g| g as u8),
            persian: persian.map(|g| g as u8),
            mapping,
            dynamic,
        })
    }

    /// One line for the log and the About message.
    pub fn summary(&self) -> String {
        let position = |group: Option<u8>| group.map_or("not found".into(), |g| format!("layout {}", g + 1));
        format!(
            "English: {}, Persian: {}, table: {} ({} keys)",
            position(self.english),
            position(self.persian),
            if self.dynamic { "from your layouts" } else { "built-in" },
            self.mapping.len()
        )
    }

    /// The layout the text should have been typed with.
    pub fn target(&self, dir: Direction) -> Option<u8> {
        match dir {
            Direction::EnToFa => self.persian,
            Direction::FaToEn => self.english,
        }
    }

    // ---- Hotkey ----

    /// Asks X to send us the hotkey. Returns false if another app has it.
    pub fn grab(&self, x: &X, hotkey: &Hotkey) -> bool {
        let Some(code) = self.hotkey_code(hotkey) else { return false };
        let mask = self.hotkey_mask(hotkey);
        for locks in self.lock_combinations() {
            let grabbed = x
                .conn
                .grab_key(false, x.root, mask | locks, code, GrabMode::ASYNC, GrabMode::ASYNC)
                .is_ok_and(|cookie| cookie.check().is_ok());
            if !grabbed {
                self.ungrab(x);
                return false;
            }
        }
        true
    }

    /// Releases the hotkey.
    pub fn ungrab(&self, x: &X) {
        const ANY_KEY: Keycode = 0;
        let _ = x.conn.ungrab_key(ANY_KEY, x.root, ModMask::ANY);
        let _ = x.conn.flush();
    }

    fn hotkey_code(&self, hotkey: &Hotkey) -> Option<Keycode> {
        let symbol = keysym_of_vk(hotkey.vk)?;
        let latin = self.english.unwrap_or(0) as usize;
        // Keypad digits are on the second level.
        [0, 1]
            .into_iter()
            .find_map(|level| self.keys.iter().find(|k| k.symbol(latin, level) == Some(symbol)))
            .map(|k| k.code)
    }

    fn hotkey_mask(&self, hotkey: &Hotkey) -> ModMask {
        let mut mask = ModMask::from(0u16);
        for (flag, bit) in [
            (MOD_SHIFT, ModMask::SHIFT),
            (MOD_CONTROL, ModMask::CONTROL),
            (MOD_ALT, self.modifier_with(ALT_L).unwrap_or(ModMask::M1)),
            (MOD_WIN, self.modifier_with(SUPER_L).unwrap_or(ModMask::M4)),
        ] {
            if hotkey.modifiers & flag != 0 {
                mask |= bit;
            }
        }
        mask
    }

    /// Caps Lock and Num Lock count as modifiers: the hotkey has to work with
    /// every combination of them.
    fn lock_combinations(&self) -> Vec<ModMask> {
        let none = ModMask::from(0u16);
        match self.modifier_with(NUM_LOCK) {
            Some(num) => vec![none, ModMask::LOCK, num, ModMask::LOCK | num],
            None => vec![none, ModMask::LOCK],
        }
    }

    /// The modifier (Mod1 to Mod5) a key belongs to.
    fn modifier_with(&self, symbol: Keysym) -> Option<ModMask> {
        let code = self.keys.iter().find(|k| k.symbol(0, 0) == Some(symbol))?.code;
        let index = self.modifiers.iter().position(|codes| codes.contains(&code))?;
        (index >= 3).then(|| ModMask::from(1u16 << index))
    }

    /// Waits until the hotkey and all modifiers are released.
    pub fn wait_for_release(&self, x: &X, hotkey: &Hotkey, timeout: Duration) -> bool {
        let mut codes: Vec<Keycode> = self.modifiers.iter().flatten().copied().collect();
        codes.extend(self.hotkey_code(hotkey));
        let deadline = Instant::now() + timeout;
        loop {
            let Some(down) = x.conn.query_keymap().ok().and_then(|c| c.reply().ok()) else {
                return false;
            };
            if !codes.iter().any(|&c| down.keys[c as usize / 8] & (1 << (c % 8)) != 0) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// ---- Simulated input ----

/// Holds `modifier` and taps `key` `times` times.
pub fn send_chord(x: &X, modifier: Keycode, key: Keycode, times: usize) -> Result<(), String> {
    let send = |type_: u8, code: Keycode| {
        x.conn
            .xtest_fake_input(type_, code, CURRENT_TIME, NONE, 0, 0, 0)
            .map(drop)
            .map_err(|e| format!("cannot simulate keys: {e}"))
    };
    send(KEY_PRESS_EVENT, modifier)?;
    for _ in 0..times {
        send(KEY_PRESS_EVENT, key)?;
        send(KEY_RELEASE_EVENT, key)?;
    }
    send(KEY_RELEASE_EVENT, modifier)?;
    x.conn.flush().map_err(|e| format!("cannot simulate keys: {e}"))
}

// ---- Active layout ----

pub fn active_group(x: &X) -> Option<u8> {
    let state = x.conn.xkb_get_state(CORE_KEYBOARD).ok()?.reply().ok()?;
    Some(state.group.into())
}

pub fn lock_group(x: &X, group: u8) {
    let none = ModMask::from(0u16);
    let group = xkb::Group::from(group);
    let _ = x.conn.xkb_latch_lock_state(CORE_KEYBOARD, none, none, true, group, none, false, 0);
    let _ = x.conn.flush();
}

// ---- Keymap ----

fn read_keys(x: &X) -> Result<Vec<Key>, Error> {
    let (all, nothing) = (xkb::MapPart::KEY_SYMS, xkb::MapPart::from(0u8));
    let no_vmods = xkb::VMod::from(0u16);
    let map = x
        .conn
        .xkb_get_map(CORE_KEYBOARD, all, nothing, 0, 0, 0, 0, 0, 0, 0, 0, no_vmods, 0, 0, 0, 0, 0, 0)?
        .reply()?;
    let first = map.first_key_sym;
    let keys = map.map.syms_rtrn.ok_or("the X server sent no keymap")?;
    Ok(keys
        .into_iter()
        .enumerate()
        .map(|(i, key)| Key {
            code: first.wrapping_add(i as u8),
            symbols: key.syms.chunks(key.width.max(1) as usize).map(<[_]>::to_vec).collect(),
        })
        .collect())
}

/// Pairs the characters both layouts have on the same key.
fn dynamic_mapping(keys: &[Key], en: usize, fa: usize) -> Mapping {
    let mut pairs = Vec::new();
    for level in [0, 1] {
        for key in keys {
            let (Some(e), Some(f)) = (key.char(en, level), key.char(fa, level)) else { continue };
            // A space stays a space (Shift+Space is ZWNJ on Persian layouts),
            // and digits are kept as typed.
            if e == ' ' || (level == 0 && e.is_ascii_digit()) {
                continue;
            }
            pairs.push((e, f));
        }
    }
    Mapping::from_pairs(pairs)
}

/// The character of a keysym. Keypad and function keys have none.
fn char_of_keysym(symbol: Keysym) -> Option<char> {
    match symbol {
        0x20..=0x7E | 0xA0..=0xFF => char::from_u32(symbol),
        // The old Arabic set follows the order of the Unicode block.
        0x5AC..=0x5F2 => char::from_u32(symbol - 0x5A0 + 0x600),
        0x0100_0100..=0x0110_FFFF => char::from_u32(symbol - 0x0100_0000),
        _ => None,
    }
}

/// Translates the virtual-key codes of `hotkey.rs`.
fn keysym_of_vk(vk: u16) -> Option<Keysym> {
    let vk = vk as Keysym;
    Some(match vk {
        0x41..=0x5A => vk + 0x20,            // letters, lower case
        0x20 | 0x30..=0x39 => vk,            // space, digits
        0x70..=0x87 => 0xFFBE + (vk - 0x70), // F1-F24
        0x60..=0x69 => 0xFFB0 + (vk - 0x60), // keypad digits
        0x6A..=0x6F => 0xFFAA + (vk - 0x6A), // keypad * + , - . /
        0x21 => 0xFF55,                      // Page Up
        0x22 => 0xFF56,                      // Page Down
        0x23 => 0xFF57,                      // End
        0x24 => 0xFF50,                      // Home
        0x25..=0x28 => 0xFF51 + (vk - 0x25), // Left, Up, Right, Down
        0x2C => 0xFF61,                      // Print Screen
        0x2D => 0xFF63,                      // Insert
        0x2E => 0xFFFF,                      // Delete
        0x08 | 0x09 | 0x0D | 0x13 | 0x1B => 0xFF00 + vk, // Backspace, Tab, Enter, Pause, Escape
        0x14 => 0xFFE5,                      // Caps Lock
        0x5D => 0xFF67,                      // Menu
        0x90 => NUM_LOCK,
        0x91 => 0xFF14, // Scroll Lock
        0xBA => ';' as Keysym,
        0xBB => '=' as Keysym,
        0xBC..=0xBF => ',' as Keysym + (vk - 0xBC), // , - . /
        0xC0 => '`' as Keysym,
        0xDB..=0xDD => '[' as Keysym + (vk - 0xDB), // [ \ ]
        0xDE => '\'' as Keysym,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms_to_characters() {
        assert_eq!(char_of_keysym(0x61), Some('a'));
        assert_eq!(char_of_keysym(0x5C7), Some('ا'));
        assert_eq!(char_of_keysym(0x5E4), Some('ل'));
        assert_eq!(char_of_keysym(0x5BF), Some('؟'));
        assert_eq!(char_of_keysym(0x0100_06CC), Some('ی'));
        assert_eq!(char_of_keysym(0xFFB1), None); // keypad 1
        assert_eq!(char_of_keysym(0xFF0D), None); // Enter
    }

    #[test]
    fn maps_keys_of_two_layouts() {
        let key = |code, en: [u32; 2], fa: [u32; 2]| Key { code, symbols: vec![en.into(), fa.into()] };
        let keys = [
            key(10, [0x31, 0x21], [0x0100_06F1, 0x21]), // 1 ! and ۱ !
            key(39, [0x73, 0x53], [0x5D3, 0x5CD]),      // s S and س ح
            Key { code: 65, symbols: vec![vec![0x20]] },
        ];
        let mapping = dynamic_mapping(&keys, 0, 1);
        assert_eq!(mapping.convert("s 1!", Direction::EnToFa), "س 1!");
        assert_eq!(mapping.len(), 2);
    }

    #[test]
    fn hotkey_names_to_keysyms() {
        for (name, symbol) in [
            ("Space", 0x20),
            ("K", 0x6B),
            ("F12", 0xFFC9),
            ("Pause", 0xFF13),
            ("Down", 0xFF54),
            ("Numpad5", 0xFFB5),
            ("Divide", 0xFFAF),
            ("/", 0x2F),
            ("]", 0x5D),
        ] {
            let hotkey = Hotkey::parse(name).unwrap();
            assert_eq!(keysym_of_vk(hotkey.vk), Some(symbol), "{name}");
        }
    }
}
