//! The hotkey operation: copy the selection (or the last word), convert it,
//! paste it back, switch the keyboard layout and restore the clipboard.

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
use crate::hotkey::{Hotkey, MOD_ALT, MOD_WIN};
use crate::input::{self, VK_C, VK_HOME, VK_RIGHT, VK_SHIFT, VK_V};
use crate::layouts::{self, Layouts};
use crate::{log, trace};
use crate::wait;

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
    let result = flip(ctx, fg);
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

/// What is selected in the target app when we are about to paste.
struct Selection {
    /// The selected text.
    text: String,
    /// Byte length of a prefix of `text` that is pasted back unchanged.
    keep: usize,
    /// True if KeyFlip made the selection (no-selection mode). The text is then
    /// always pasted back, even unchanged, so the caret returns to where it was.
    ours: bool,
}

/// Returns `Ok(true)` when something was pasted.
fn flip(ctx: &Context, fg: HWND) -> Result<bool, String> {
    if ctx.hotkey.modifiers & (MOD_ALT | MOD_WIN) != 0 {
        input::send_mask_key();
    }
    if !input::wait_for_release(&ctx.hotkey.keys_to_release(), RELEASE_TIMEOUT) {
        return Err("hotkey keys still held down".into());
    }

    trace!("keys released");
    let selection = match copy_selection(ctx.hwnd) {
        Some(text) => Selection { text, keep: 0, ours: false },
        None if ctx.config.no_selection == NoSelection::LastWord => {
            match select_last_word(ctx.hwnd)? {
                Some(selection) => selection,
                None => return Ok(false),
            }
        }
        None => return Ok(false),
    };

    let (prefix, body) = selection.text.split_at(selection.keep);
    let mapping = &ctx.layouts.mapping;
    let dir = choose_direction(mapping, body, ctx.layouts.direction_hint(fg));
    let converted = mapping.convert(body, dir);
    let changed = converted != body;
    trace!(
        "selection: {} chars (keep {} bytes, ours {}), {:?}, changed {}",
        selection.text.chars().count(),
        selection.keep,
        selection.ours,
        dir,
        changed
    );
    if !changed && !selection.ours {
        return Ok(false); // leave the user's selection alone
    }

    if !clipboard::set_text_private(ctx.hwnd, &format!("{prefix}{converted}")) {
        return Err("could not write the converted text to the clipboard".into());
    }
    if !input::ctrl(VK_V) {
        return Err("SendInput(Ctrl+V) failed".into());
    }

    if changed && ctx.config.switch_layout {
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

/// Selects the word before the cursor (no-selection mode).
///
/// `Ctrl+Shift+Left` is not used because editors treat `,` `;` `[` `'` as word
/// boundaries, while on the Persian layout those keys are letters (`o,fd` is
/// "خوبی"). Instead:
///
/// 1. `Shift+Home` selects from the cursor to the start of the line; copying
///    it tells us exactly what is before the cursor.
/// 2. `Shift+Right` x (length of the text before the last word) shrinks the
///    selection to just the last word; a second copy verifies it.
/// 3. If that didn't work (e.g. in right-to-left text, where arrow keys move
///    visually), select to the line start again and paste the part before the
///    word back unchanged.
///
/// The selection anchor stays at the cursor throughout, so pasting puts the
/// caret back where it was.
fn select_last_word(owner: HWND) -> Result<Option<Selection>, String> {
    if !input::send_chord(&[VK_SHIFT], &[VK_HOME]) {
        return Err("SendInput(Shift+Home) failed".into());
    }
    let Some(line) = copy_selection(owner) else {
        return Ok(None); // cursor at the start of the line, or not a text field
    };
    let Some(word) = trailing_word(&line).map(str::to_string) else {
        // Only whitespace before the cursor: paste it back to deselect.
        return Ok(Some(Selection { keep: line.len(), text: line, ours: true }));
    };
    let prefix_chars = line.chars().count() - word.chars().count();
    if prefix_chars == 0 {
        return Ok(Some(Selection { text: line, keep: 0, ours: true }));
    }

    input::shift_repeat(VK_RIGHT, prefix_chars);
    if copy_selection(owner).as_deref() == Some(word.as_str()) {
        return Ok(Some(Selection { text: word, keep: 0, ours: true }));
    }

    input::send_chord(&[VK_SHIFT], &[VK_HOME]);
    match copy_selection(owner) {
        Some(text) if text.ends_with(&word) => {
            let keep = text.len() - word.len();
            Ok(Some(Selection { text, keep, ours: true }))
        }
        _ => Err("could not select the last word".into()),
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
