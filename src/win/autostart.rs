//! "Start with Windows": a value under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. No admin rights needed.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("KeyFlip");

/// The command line stored in the Run key: the quoted path of this exe.
fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

/// The current Run value, if any.
fn current_value() -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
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

/// True if a Run entry exists that starts *this* exe.
pub fn is_enabled() -> bool {
    match (current_value(), command()) {
        (Some(v), Some(c)) => v.eq_ignore_ascii_case(&c),
        _ => false,
    }
}

/// True if a Run entry exists that points somewhere else (the exe was moved).
pub fn is_stale() -> bool {
    current_value().is_some() && !is_enabled()
}

struct RunKey(HKEY);

impl RunKey {
    fn open() -> Result<RunKey, String> {
        let mut key = HKEY::default();
        let err = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key) };
        if err.is_err() {
            return Err(format!("cannot open the Run key: {err:?}"));
        }
        Ok(RunKey(key))
    }
}

impl Drop for RunKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Adds or removes the Run entry.
pub fn set(enabled: bool) -> Result<(), String> {
    let key = RunKey::open()?;
    if enabled {
        let cmd = command().ok_or("cannot determine the exe path")?;
        let bytes: Vec<u8> = cmd
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let err = unsafe { RegSetValueExW(key.0, VALUE_NAME, None, REG_SZ, Some(&bytes)) };
        if err.is_err() {
            return Err(format!("cannot write the Run value: {err:?}"));
        }
    } else {
        let err = unsafe { RegDeleteValueW(key.0, VALUE_NAME) };
        if err.is_err() && current_value().is_some() {
            return Err(format!("cannot delete the Run value: {err:?}"));
        }
    }
    Ok(())
}
