//! Tiny append-only log file: `%APPDATA%\KeyFlip\keyflip.log`.
//!
//! Only errors and important events are written. The text being converted is
//! never logged. When the file grows past [`MAX_LOG_BYTES`] it is moved to
//! `keyflip.log.1` (replacing an older backup) and a new file is started.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_LOG_BYTES: u64 = 256 * 1024;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Sets the log file location. Called once at startup.
pub fn init(path: PathBuf) {
    let _ = LOG_PATH.set(path);
}

pub fn path() -> Option<&'static PathBuf> {
    LOG_PATH.get()
}

/// Appends one line. Failures are ignored: logging must never break the app.
pub fn write(message: &str) {
    let Some(path) = LOG_PATH.get() else { return };
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = fs::rename(path, path.with_extension("log.1"));
        }
    }
    let t = unsafe { GetLocalTime() };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}\r\n",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, message
    );
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// `log!("format {}", args)` writes one line to the log file.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::log::write(&format!($($arg)*))
    };
}
