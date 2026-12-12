//! The hotkey operation: copy the selection (or the last word), convert it,
//! paste it back, switch the keyboard layout and restore the clipboard.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::clipboard::{self, Copied};
use crate::config::{Config, NoSelection};
use crate::convert::choose_direction;
use crate::hotkey::Hotkey;
use crate::input::{self, VK_C, VK_HOME, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_V};
use crate::layouts::{self, Layouts};
use crate::log;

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
    let result = flip(ctx, fg);
    if let Ok(true) = result {
        sleep(PASTE_SETTLE);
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

/// Returns `Ok(true)` when something was pasted.
fn flip(ctx: &Context, fg: HWND) -> Result<bool, String> {
    if !input::wait_for_release(&ctx.hotkey.keys_to_release(), RELEASE_TIMEOUT) {
        return Err("hotkey keys still held down".into());
    }

    let (text, selected_by_us) = match copy_selection(ctx.hwnd) {
        Some(text) => (text, false),
        None if ctx.config.no_selection == NoSelection::LastWord => {
            match select_last_word(ctx.hwnd)? {
                Some(word) => (word, true),
                None => return Ok(false),
            }
        }
        None => return Ok(false),
    };

    let mapping = &ctx.layouts.mapping;
    let dir = choose_direction(mapping, &text, ctx.layouts.direction_hint(fg));
    let converted = mapping.convert(&text, dir);
    if converted == text {
        if selected_by_us {
            input::tap(VK_RIGHT);
        }
        return Ok(false);
    }

    if !clipboard::set_text_private(ctx.hwnd, &converted) {
        if selected_by_us {
            input::tap(VK_RIGHT);
        }
        return Err("could not write the converted text to the clipboard".into());
    }
    if !input::ctrl(VK_V) {
        return Err("SendInput(Ctrl+V) failed".into());
    }

    if ctx.config.switch_layout {
        if let Some(target) = ctx.layouts.target(dir) {
            if !layouts::switch_foreground(target.hkl) {
                log!("could not switch the keyboard layout");
            }
        }
    }
    Ok(true)
}

/// Sends Ctrl+C and returns the copied text, or `None` if nothing was selected.
fn copy_selection(owner: HWND) -> Option<String> {
    let before = clipboard::sequence();
    if !input::ctrl(VK_C) {
        return None;
    }
    let start = Instant::now();
    while start.elapsed() < COPY_TIMEOUT {
        sleep(Duration::from_millis(10));
        if clipboard::sequence() == before {
            continue;
        }
        match clipboard::read_text(owner) {
            Copied::Text(t) if !t.is_empty() => return Some(t),
            Copied::Text(_) | Copied::EmptySelectionLine => return None,
            Copied::NoText => {} // the app may still be writing; keep waiting
        }
    }
    None
}

/// The last word of `line` together with any whitespace after it, e.g.
/// `"foo sghl "` -> `"sghl "`. Returns `None` if there is no word.
pub fn trailing_word(line: &str) -> Option<&str> {
    let trimmed = line.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    let start = trimmed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    Some(&line[start..])
}

/// Selects the word before the cursor and returns it.
///
/// `Ctrl+Shift+Left` is not used because editors treat `,` `;` `[` `'` as word
/// boundaries, but on the Persian layout those keys are letters (`o,fd` is
/// "خوبی"). Instead: select to the start of the line, copy it, collapse the
/// selection, and select exactly the last word with Shift+Left. A final copy
/// verifies that the selection matches.
fn select_last_word(owner: HWND) -> Result<Option<String>, String> {
    if !input::send_chord(&[VK_SHIFT], &[VK_HOME]) {
        return Err("SendInput(Shift+Home) failed".into());
    }
    let Some(line) = copy_selection(owner) else {
        return Ok(None); // cursor at the start of the line, or not a text field
    };
    input::tap(VK_RIGHT); // collapse the selection back to the cursor
    let Some(word) = trailing_word(&line) else {
        return Ok(None);
    };
    let word = word.to_string();
    input::shift_repeat(VK_LEFT, word.chars().count());
    match copy_selection(owner) {
        Some(selected) if selected == word => Ok(Some(word)),
        _ => {
            input::tap(VK_RIGHT);
            Err("could not select the last word".into())
        }
    }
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

#[cfg(test)]
mod tests {
    use super::trailing_word;

    #[test]
    fn trailing_word_cases() {
        assert_eq!(trailing_word("sghl o,fd"), Some("o,fd"));
        assert_eq!(trailing_word("sghl "), Some("sghl "));
        assert_eq!(trailing_word("  ivg\t"), Some("ivg\t"));
        assert_eq!(trailing_word("word"), Some("word"));
        assert_eq!(trailing_word("سلام خوبی"), Some("خوبی"));
        assert_eq!(trailing_word("   "), None);
        assert_eq!(trailing_word(""), None);
    }
}
