//! Registration of the global hotkey with Windows.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};

use crate::hotkey::Hotkey;

const MOD_NOREPEAT: u32 = 0x4000;
/// The id passed to `RegisterHotKey`.
const HOTKEY_ID: i32 = 1;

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
