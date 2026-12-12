//! Game mode: release the hotkey while a fullscreen app or an excluded program
//! is in front, so the key combination reaches it.
//!
//! Foreground changes arrive through `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`
//! (event-driven, no polling). The hook callback only posts a message to the
//! main window; the decision is made in the normal message loop.

use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetDesktopWindow, GetShellWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    EVENT_SYSTEM_FOREGROUND, GA_ROOT, GWL_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_APP, WS_CAPTION,
};

use crate::config::Config;

/// Posted to the main window when the foreground window changes;
/// `lParam` is the new foreground window.
pub const WM_FOREGROUND_CHANGED: u32 = WM_APP + 2;

static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let target = HWND(NOTIFY_HWND.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(target), WM_FOREGROUND_CHANGED, WPARAM(0), LPARAM(window.0 as isize));
    }
}

/// Owns the WinEvent hook; unhooks on drop.
pub struct ForegroundHook(HWINEVENTHOOK);

impl ForegroundHook {
    /// Starts sending [`WM_FOREGROUND_CHANGED`] to `notify`.
    pub fn install(notify: HWND) -> Option<ForegroundHook> {
        NOTIFY_HWND.store(notify.0 as isize, Ordering::Relaxed);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        (!hook.is_invalid()).then_some(ForegroundHook(hook))
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

/// Why the hotkey should be released for `window`, or `None` if KeyFlip may
/// keep it.
pub fn reason_to_yield(window: HWND, config: &Config) -> Option<String> {
    if window.is_invalid() {
        return None;
    }
    let window = unsafe { GetAncestor(window, GA_ROOT) };
    if window.is_invalid() || is_shell_window(window) {
        return None;
    }
    if !config.excluded_apps.is_empty() {
        if let Some(name) = process_name(window) {
            if config.excluded_apps.iter().any(|e| e.trim().eq_ignore_ascii_case(&name)) {
                return Some(format!("excluded app {name}"));
            }
        }
    }
    if config.disable_in_fullscreen && is_fullscreen(window) {
        let name = process_name(window).unwrap_or_else(|| "?".into());
        return Some(format!("fullscreen app {name}"));
    }
    None
}

/// The desktop and the taskbar cover the whole screen too, but are not games.
fn is_shell_window(window: HWND) -> bool {
    unsafe {
        if window == GetDesktopWindow() || window == GetShellWindow() {
            return true;
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(window, &mut buf) as usize;
        let class = String::from_utf16_lossy(&buf[..len]);
        matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

fn covers(outer: &RECT, inner: &RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

fn is_fullscreen(window: HWND) -> bool {
    // Exclusive (D3D) fullscreen, or Windows' own "busy / fullscreen" state.
    if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY {
            return true;
        }
    }
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        // A normal maximized window can cover the whole monitor when the
        // taskbar auto-hides; it still has a title bar, so it isn't a game.
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        if IsZoomed(window).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        covers(&rect, &info.rcMonitor)
    }
}

/// File name of the process that owns `window`, e.g. `"cs2.exe"`.
pub fn process_name(window: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_cover() {
        let monitor = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(covers(&monitor, &monitor));
        let bigger = RECT { left: -8, top: -8, right: 1928, bottom: 1088 };
        assert!(covers(&bigger, &monitor));
        let window = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert!(!covers(&window, &monitor));
    }
}
