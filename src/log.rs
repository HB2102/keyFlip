//! Tiny append-only log file: `%APPDATA%\KeyFlip\keyflip.log` on Windows,
//! `~/.local/state/keyflip/keyflip.log` on Linux.
//!
//! Only errors and important events are written. The text being converted is
//! never logged. When the file grows past [`MAX_LOG_BYTES`] it is moved to
//! `keyflip.log.1` (replacing an older backup) and a new file is started.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

const MAX_LOG_BYTES: u64 = 256 * 1024;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static VERBOSE: AtomicBool = AtomicBool::new(false);

/// The folder the log is in.
#[cfg(windows)]
pub fn dir() -> PathBuf {
    crate::config::dir()
}

#[cfg(not(windows))]
pub fn dir() -> PathBuf {
    crate::config::xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// Opens the log. Called once at startup. Setting the
/// environment variable `KEYFLIP_DEBUG=1` enables step-by-step tracing
/// (lengths and timings only, never the text itself).
pub fn init() {
    let dir = dir();
    let _ = fs::create_dir_all(&dir);
    let _ = LOG_PATH.set(dir.join("keyflip.log"));
    VERBOSE.store(std::env::var_os("KEYFLIP_DEBUG").is_some(), Ordering::Relaxed);
}

pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

#[cfg(windows)]
const NEWLINE: &str = "\r\n";
#[cfg(not(windows))]
const NEWLINE: &str = "\n";

/// Local time.
#[cfg(windows)]
fn timestamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// UTC: the standard library has no access to the time zone.
#[cfg(not(windows))]
fn timestamp() -> String {
    let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days(secs / 86_400);
    let s = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Days since 1970-01-01 to (year, month, day).
#[cfg(any(not(windows), test))]
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468; // days since 0000-03-01
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}

/// Appends one line. Failures are ignored: logging must never break the app.
pub fn write(message: &str) {
    let Some(path) = LOG_PATH.get() else { return };
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = fs::rename(path, path.with_extension("log.1"));
        }
    }
    let line = format!("{} {message}{NEWLINE}", timestamp());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// `trace!(...)` writes a line only when `KEYFLIP_DEBUG` is set.
#[macro_export]
macro_rules! trace {
    ($($arg:tt)*) => {
        if $crate::log::verbose() {
            $crate::log::write(&format!("[trace] {}", format_args!($($arg)*)))
        }
    };
}

/// `log!("format {}", args)` writes one line to the log file.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::log::write(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::civil_from_days;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(19_783), (2024, 3, 1));
        assert_eq!(civil_from_days(20_453), (2025, 12, 31));
    }
}
