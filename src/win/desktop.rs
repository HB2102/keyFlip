//! Runs a flip on Windows: clipboard, simulated keys and layout switching.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::clipboard::{self, Copied};
use super::input::{self, VK_C, VK_HOME, VK_RIGHT, VK_SHIFT, VK_V};
use super::layouts::{self, Layouts};
use super::wait;
use crate::config::Config;
use crate::convert::Direction;
use crate::flip::{flip, Desktop};
use crate::hotkey::{Hotkey, MOD_ALT, MOD_WIN};
use crate::{log, trace};

/// How long the user may keep holding the hotkey before we give up.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(500);
/// How long to wait for the target app to put the copied text on the clipboard.
const COPY_TIMEOUT: Duration = Duration::from_millis(300);
/// How long the target app gets to read the pasted text before the clipboard is restored.
const PASTE_SETTLE: Duration = Duration::from_millis(250);

pub struct Context<'a> {
    /// Our own (hidden) window; used as clipboard owner.
    pub hwnd: HWND,
    pub hotkey: &'a Hotkey,
    pub config: &'a Config,
    pub layouts: &'a Layouts,
}

/// Runs one flip. Errors are logged; the clipboard is always restored.
pub fn run(ctx: &Context) {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return;
    }
    if is_elevated(window_process(fg)) && !is_elevated(Some(current_process())) {
        log!("foreground window runs as administrator; Windows blocks input to it (UIPI)");
        return;
    }
    let Some(snapshot) = clipboard::save(ctx.hwnd) else {
        log!("could not open the clipboard (held by another app)");
        return;
    };

    let started = Instant::now();
    trace!("hotkey: clipboard saved ({} formats)", snapshot.format_count());
    let result = release_keys(ctx.hotkey).and_then(|()| {
        let mut desktop = WinDesktop { hwnd: ctx.hwnd, foreground: fg, layouts: ctx.layouts };
        flip(&mut desktop, ctx.config, &ctx.layouts.mapping)
    });
    trace!("flip result {:?} after {} ms", result, started.elapsed().as_millis());
    if let Ok(true) = result {
        wait::sleep(PASTE_SETTLE);
    }
    if let Err(e) = &result {
        log!("flip aborted: {e}");
    }
    if !clipboard::restore(ctx.hwnd, &snapshot) {
        log!(
            "could not fully restore the clipboard ({} formats)",
            snapshot.format_count()
        );
    }
    if started.elapsed() > Duration::from_secs(2) {
        log!("flip took {} ms", started.elapsed().as_millis());
    }
}

/// Waits until the user lets go of the hotkey.
fn release_keys(hotkey: &Hotkey) -> Result<(), String> {
    if hotkey.modifiers & (MOD_ALT | MOD_WIN) != 0 {
        input::send_mask_key();
    }
    if !input::wait_for_release(&hotkey.keys_to_release(), RELEASE_TIMEOUT) {
        return Err("hotkey keys still held down".into());
    }
    trace!("keys released");
    Ok(())
}

struct WinDesktop<'a> {
    hwnd: HWND,
    foreground: HWND,
    layouts: &'a Layouts,
}

impl Desktop for WinDesktop<'_> {
    fn copy_selection(&mut self) -> Option<String> {
        copy_selection(self.hwnd)
    }

    fn select_to_line_start(&mut self) -> Result<(), String> {
        if !input::send_chord(&[VK_SHIFT], &[VK_HOME]) {
            return Err("SendInput(Shift+Home) failed".into());
        }
        Ok(())
    }

    fn shrink_selection(&mut self, chars: usize) {
        input::shift_repeat(VK_RIGHT, chars);
    }

    fn paste(&mut self, text: &str) -> Result<(), String> {
        if !clipboard::set_text_private(self.hwnd, text) {
            return Err("could not write the converted text to the clipboard".into());
        }
        if !input::ctrl(VK_V) {
            return Err("SendInput(Ctrl+V) failed".into());
        }
        Ok(())
    }

    fn direction_hint(&self) -> Direction {
        self.layouts.direction_hint(self.foreground)
    }

    fn switch_layout(&mut self, dir: Direction) {
        if let Some(target) = self.layouts.target(dir) {
            if !layouts::switch_foreground(target.hkl) {
                log!("could not switch the keyboard layout");
            }
        }
    }
}

/// Sends Ctrl+C and returns the copied text, or `None` if nothing was selected.
fn copy_selection(owner: HWND) -> Option<String> {
    let before = clipboard::sequence();
    if !input::ctrl(VK_C) {
        return None;
    }
    let start = Instant::now();
    while start.elapsed() < COPY_TIMEOUT {
        wait::sleep(Duration::from_millis(10));
        if clipboard::sequence() == before {
            continue;
        }
        let copied = clipboard::read_text(owner);
        trace!(
            "copy after {} ms: {}",
            start.elapsed().as_millis(),
            match &copied {
                Copied::Busy => "busy".to_string(),
                Copied::NoText => "no text".to_string(),
                Copied::EmptySelectionLine => "line copy (empty selection)".to_string(),
                Copied::Text(t) => format!("{} chars", t.chars().count()),
            }
        );
        match copied {
            Copied::Text(t) if !t.is_empty() => return Some(t),
            // Some apps empty the clipboard when copying an empty selection.
            Copied::Text(_) | Copied::EmptySelectionLine | Copied::NoText => return None,
            Copied::Busy => {} // the app is still writing; keep waiting
        }
    }
    trace!("copy: nothing after {} ms", COPY_TIMEOUT.as_millis());
    None
}

fn current_process() -> HANDLE {
    unsafe { GetCurrentProcess() }
}

/// Opens the process that owns `window` (for querying only).
fn window_process(window: HWND) -> Option<HANDLE> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()
    }
}

/// True if the process runs elevated. A process we can't even open is treated
/// as elevated, since that is the usual reason. Closes `process` unless it is
/// the current-process pseudo handle.
fn is_elevated(process: Option<HANDLE>) -> bool {
    let Some(process) = process else { return true };
    let pseudo = process == current_process();
    let mut elevated = false;
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok() {
            let mut info = TOKEN_ELEVATION::default();
            let mut len = 0;
            if GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut info as *mut _ as *mut _),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            )
            .is_ok()
            {
                elevated = info.TokenIsElevated != 0;
            }
            let _ = CloseHandle(token);
        } else {
            elevated = true;
        }
        if !pseudo {
            let _ = CloseHandle(process);
        }
    }
    elevated
}
