//! Runs a flip on X11: clipboard, simulated keys and layout switching.

use std::time::{Duration, Instant};

use super::clipboard::Clipboard;
use super::keyboard::{self, Keyboard};
use super::x11::X;
use crate::config::Config;
use crate::convert::Direction;
use crate::flip::{flip, Desktop};
use crate::hotkey::Hotkey;
use crate::{log, trace};

/// How long the user may keep holding the hotkey before we give up.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(500);
/// How long to wait for the target app to copy its selection.
const COPY_TIMEOUT: Duration = Duration::from_millis(300);
/// How long a slow app gets to fetch the pasted text...
const PASTE_TIMEOUT: Duration = Duration::from_millis(1000);
/// ...and how long we keep offering it after the first request, which may have
/// come from a clipboard manager.
const PASTE_SETTLE: Duration = Duration::from_millis(250);

/// Runs one flip. Errors are logged; the clipboard is always restored.
pub fn run(x: &X, clipboard: &mut Clipboard, keyboard: &Keyboard, hotkey: &Hotkey, config: &Config) {
    let started = Instant::now();
    if !keyboard.wait_for_release(x, hotkey, RELEASE_TIMEOUT) {
        log!("flip aborted: hotkey keys still held down");
        return;
    }
    let Some(snapshot) = clipboard.save() else {
        log!("flip aborted: the app that owns the clipboard does not answer");
        return;
    };
    trace!("clipboard saved ({} formats)", snapshot.format_count());

    // Not every app understands Ctrl+C and Ctrl+V with a Persian layout.
    let group = keyboard::active_group(x);
    if let Some(english) = keyboard.english {
        keyboard::lock_group(x, english);
    }
    let mut desktop = X11Desktop { x, clipboard, keyboard, group, switch_to: None };
    let result = flip(&mut desktop, config, &keyboard.mapping);
    let final_group = desktop.switch_to.or(group);
    trace!("flip result {result:?} after {} ms", started.elapsed().as_millis());

    match &result {
        Ok(true) => {
            if !clipboard.wait_for_fetch(PASTE_TIMEOUT) {
                log!("the app did not fetch the converted text");
            }
            clipboard.sleep(PASTE_SETTLE);
        }
        Ok(false) => {}
        Err(e) => log!("flip aborted: {e}"),
    }
    if let Some(group) = final_group {
        keyboard::lock_group(x, group);
    }
    clipboard.restore(snapshot);
}

struct X11Desktop<'a> {
    x: &'a X,
    clipboard: &'a mut Clipboard,
    keyboard: &'a Keyboard,
    /// The layout that was active when the hotkey was pressed.
    group: Option<u8>,
    /// The layout to activate at the end, when the app has handled Ctrl+V.
    switch_to: Option<u8>,
}

impl Desktop for X11Desktop<'_> {
    fn copy_selection(&mut self) -> Option<String> {
        let keys = self.keyboard.press;
        self.clipboard.expect_copy();
        keyboard::send_chord(self.x, keys.control, keys.c, 1).ok()?;
        self.clipboard.wait_for_copy(COPY_TIMEOUT)
    }

    fn select_to_line_start(&mut self) -> Result<(), String> {
        let keys = self.keyboard.press;
        keyboard::send_chord(self.x, keys.shift, keys.home, 1)
    }

    fn shrink_selection(&mut self, chars: usize) {
        let keys = self.keyboard.press;
        let _ = keyboard::send_chord(self.x, keys.shift, keys.right, chars);
    }

    fn paste(&mut self, text: &str) -> Result<(), String> {
        if !self.clipboard.set_text(text) {
            return Err("could not take over the clipboard".into());
        }
        let keys = self.keyboard.press;
        keyboard::send_chord(self.x, keys.control, keys.v, 1)
    }

    fn direction_hint(&self) -> Direction {
        if self.group.is_some() && self.group == self.keyboard.persian {
            Direction::FaToEn
        } else {
            Direction::EnToFa
        }
    }

    fn switch_layout(&mut self, dir: Direction) {
        self.switch_to = self.keyboard.target(dir);
    }
}
