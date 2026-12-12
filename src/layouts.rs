//! Installed keyboard layouts: finding the English and Persian layouts,
//! building the character mapping from them with `ToUnicodeEx`, and switching
//! the input language of the foreground window.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, MapVirtualKeyExW, ToUnicodeEx, HKL,
    MAPVK_VK_TO_VSC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW, GUITHREADINFO,
    WM_INPUTLANGCHANGEREQUEST,
};

use crate::convert::{Direction, Mapping};
use crate::log;

const LANG_ENGLISH: u16 = 0x09;
const LANG_PERSIAN: u16 = 0x29;

/// KLID of "Persian" (legacy).
const KLID_PERSIAN_LEGACY: &str = "00000429";

/// A keyboard layout handle plus its KLID string (e.g. "00050429").
#[derive(Clone, Debug)]
pub struct Layout {
    pub hkl: HKL,
    pub klid: String,
}

/// The layouts in use and the mapping built from them.
pub struct Layouts {
    pub english: Option<Layout>,
    pub persian: Option<Layout>,
    pub mapping: Mapping,
    /// Short description for the log ("dynamic", "static: standard", ...).
    pub source: String,
}

fn primary_lang(hkl: HKL) -> u16 {
    (hkl.0 as usize & 0x3FF) as u16
}

fn installed_layouts() -> Vec<HKL> {
    unsafe {
        let count = GetKeyboardLayoutList(None);
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![HKL::default(); count as usize];
        let n = GetKeyboardLayoutList(Some(&mut list));
        list.truncate(n.max(0) as usize);
        list
    }
}

/// Works out the KLID of an HKL without activating it.
///
/// The high word of an HKL is either the layout's language id (default layouts,
/// KLID `0000xxxx`) or `0xFnnn`, where `nnn` is the "Layout Id" value of a
/// variant layout under `HKLM\...\Keyboard Layouts\<KLID>`.
fn klid_of(hkl: HKL) -> String {
    let raw = hkl.0 as usize as u32;
    let lang = raw & 0xFFFF;
    let device = raw >> 16;
    if device & 0xF000 == 0xF000 {
        let layout_id = format!("{:04x}", device & 0x0FFF);
        // Variant KLIDs look like 000n<lang>; try the common range.
        for prefix in 1..=0x20u32 {
            let klid = format!("{:04X}{:04X}", prefix, lang);
            if registry_layout_id(&klid).is_some_and(|id| id.eq_ignore_ascii_case(&layout_id)) {
                return klid;
            }
        }
        format!("0000{lang:04X}")
    } else if device & 0xF000 == 0xE000 {
        // IME: not a plain keyboard layout.
        format!("{raw:08X}")
    } else {
        format!("0000{device:04X}")
    }
}

fn registry_layout_id(klid: &str) -> Option<String> {
    let subkey = HSTRING::from(format!(
        "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\{klid}"
    ));
    let value = HSTRING::from("Layout Id");
    let mut buf = [0u16; 16];
    let mut size = (buf.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if err.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Chooses a layout of `lang`, preferring `override_klid` when it is installed.
fn pick(all: &[Layout], lang: u16, override_klid: Option<&str>) -> Option<Layout> {
    if let Some(want) = override_klid {
        if let Some(l) = all.iter().find(|l| l.klid.eq_ignore_ascii_case(want)) {
            return Some(l.clone());
        }
        log!("configured layout {want} is not installed; using the first match");
    }
    all.iter().find(|l| primary_lang(l.hkl) == lang).cloned()
}

/// Character produced by `vk` (+ Shift) on `hkl`, if it is a single
/// printable character. Uses flag 0x4 so dead-key state is left untouched.
fn char_for_key(vk: u32, shift: bool, hkl: HKL) -> Option<char> {
    let mut state = [0u8; 256];
    if shift {
        state[0x10] = 0x80; // VK_SHIFT
    }
    let mut buf = [0u16; 8];
    let n = unsafe {
        let scan = MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, Some(hkl));
        ToUnicodeEx(vk, scan, &state, &mut buf, 0x4, Some(hkl))
    };
    if n != 1 {
        return None; // nothing, a dead key, or several characters
    }
    let c = char::from_u32(buf[0] as u32)?;
    if c.is_control() {
        return None;
    }
    Some(c)
}

/// Builds `(english, persian)` pairs from two installed layouts.
fn dynamic_mapping(en: HKL, fa: HKL) -> Mapping {
    let skip = |vk: u32, shift: bool| match vk {
        0x20 => true,               // space must stay a space (Shift+Space is ZWNJ on Persian)
        0x30..=0x39 => !shift,      // digits are kept as typed; Shift+digit symbols are mapped
        0x60..=0x6F => true,        // numpad
        _ => false,
    };
    let mut pairs = Vec::new();
    for shift in [false, true] {
        for vk in 0x20..=0xFEu32 {
            if skip(vk, shift) {
                continue;
            }
            if let (Some(e), Some(f)) = (char_for_key(vk, shift, en), char_for_key(vk, shift, fa)) {
                pairs.push((e, f));
            }
        }
    }
    Mapping::from_pairs(pairs)
}

fn static_mapping(persian_klid: Option<&str>) -> (Mapping, &'static str) {
    if persian_klid.is_some_and(|k| k.eq_ignore_ascii_case(KLID_PERSIAN_LEGACY)) {
        (Mapping::persian_legacy(), "static: Persian (legacy)")
    } else {
        (Mapping::persian_standard(), "static: Persian (Standard)")
    }
}

/// Finds the layouts and builds the mapping. Never fails: falls back to the
/// static tables when needed.
pub fn load(english_override: Option<&str>, persian_override: Option<&str>) -> Layouts {
    let all: Vec<Layout> = installed_layouts()
        .into_iter()
        .map(|hkl| Layout { hkl, klid: klid_of(hkl) })
        .collect();
    let english = pick(&all, LANG_ENGLISH, english_override);
    let persian = pick(&all, LANG_PERSIAN, persian_override);

    let persian_klid = persian.as_ref().map(|l| l.klid.as_str()).or(persian_override);
    let (mut mapping, mut source) = match (&english, &persian) {
        (Some(en), Some(fa)) => (dynamic_mapping(en.hkl, fa.hkl), "dynamic".to_string()),
        _ => (Mapping::default(), String::new()),
    };
    // A real Persian layout maps well over 50 keys; anything much smaller means
    // the dynamic build didn't work.
    if mapping.len() < 30 {
        let (m, s) = static_mapping(persian_klid);
        mapping = m;
        source = s.to_string();
    } else {
        mapping.add_fa_fallback(&Mapping::persian_standard());
        mapping.add_fa_fallback(&Mapping::persian_legacy());
        mapping = mapping.with_common_aliases();
    }
    log!(
        "layouts: english={} persian={} mapping={} ({} keys)",
        english.as_ref().map_or("none", |l| l.klid.as_str()),
        persian.as_ref().map_or("none", |l| l.klid.as_str()),
        source,
        mapping.len()
    );
    Layouts { english, persian, mapping, source }
}

impl Layouts {
    /// One-line description for the About box.
    pub fn summary(&self) -> String {
        format!(
            "English layout: {}\nPersian layout: {}\nMapping: {} ({} keys)",
            self.english.as_ref().map_or("not installed", |l| l.klid.as_str()),
            self.persian.as_ref().map_or("not installed", |l| l.klid.as_str()),
            self.source,
            self.mapping.len()
        )
    }

    /// The layout to switch to after converting in `dir`.
    pub fn target(&self, dir: Direction) -> Option<&Layout> {
        match dir {
            Direction::EnToFa => self.persian.as_ref(),
            Direction::FaToEn => self.english.as_ref(),
        }
    }

    /// Guesses the direction from the layout active in `window`: text typed
    /// while the Persian layout is active is Persian-typed text, and so on.
    pub fn direction_hint(&self, window: HWND) -> Direction {
        if primary_lang(window_layout(window)) == LANG_PERSIAN {
            Direction::FaToEn
        } else {
            Direction::EnToFa
        }
    }
}

/// The keyboard layout of the thread that owns `window`.
pub fn window_layout(window: HWND) -> HKL {
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        GetKeyboardLayout(thread)
    }
}

/// Asks the focused window of the foreground app to switch to `hkl`.
pub fn switch_foreground(hkl: HKL) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let target = if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndFocus.is_invalid() {
            info.hwndFocus
        } else {
            fg
        };
        PostMessageW(Some(target), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl.0 as isize))
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares the mapping built from the installed layouts with the static
    /// table. Only meaningful on a machine with US English and Persian
    /// (Standard) installed, so it is ignored by default:
    /// `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dynamic_mapping_matches_static_table() {
        let layouts = load(None, None);
        println!("source: {} ({} keys)", layouts.source, layouts.mapping.len());
        let reference = Mapping::persian_standard();
        let mut diffs = Vec::new();
        for (en, fa) in reference.pairs() {
            let got = layouts.mapping.map_char(en, Direction::EnToFa);
            if got != fa {
                diffs.push(format!("{en:?}: static {fa:?} ({:04X}), dynamic {got:?} ({:04X})", fa as u32, got as u32));
            }
        }
        for (en, fa) in layouts.mapping.pairs() {
            if !reference.is_mapped(en, Direction::EnToFa) {
                diffs.push(format!("{en:?}: only dynamic -> {fa:?} ({:04X})", fa as u32));
            }
        }
        diffs.sort();
        for d in &diffs {
            println!("{d}");
        }
        assert!(diffs.is_empty());
    }
}

