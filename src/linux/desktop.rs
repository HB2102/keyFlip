//! Runs a flip on Linux: clipboard, simulated keys and layout switching.

use std::time::{Duration, Instant};

use super::clipboard::Clipboard;
use super::keyboard::{self, Keyboard};
use super::x11::X;
use crate::config::Config;
use crate::convert::{Direction, Mapping};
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

/// Pressing keys and switching layouts, which X11 and Wayland do differently.
pub trait Input {
    /// Waits until the user lets go of the hotkey. Returns false if they don't.
    fn wait_for_release(&mut self, clipboard: &mut Clipboard) -> bool;
    fn copy(&mut self) -> Result<(), String>;
    fn paste(&mut self) -> Result<(), String>;
    fn select_to_line_start(&mut self) -> Result<(), String>;
    fn shrink_selection(&mut self, chars: usize) -> Result<(), String>;
    /// The Persian layout was active when the hotkey was pressed.
    fn persian_active(&self) -> bool;
    /// Ends the flip. `switch` is the direction of the conversion if the layout
    /// should follow it.
    fn finish(&mut self, switch: Option<Direction>);
}

/// Runs one flip. Errors are logged; the clipboard is always restored.
pub fn run(input: &mut dyn Input, clipboard: &mut Clipboard, mapping: &Mapping, config: &Config) {
    let started = Instant::now();
    if !input.wait_for_release(clipboard) {
        log!("flip aborted: hotkey keys still held down");
        return;
    }
    trace!("keys released after {} ms", started.elapsed().as_millis());
    let Some(snapshot) = clipboard.save() else {
        log!("flip aborted: the app that owns the clipboard does not answer");
        input.finish(None);
        return;
    };
    trace!("clipboard saved ({} formats)", snapshot.format_count());

    let mut desktop = LinuxDesktop { input, clipboard, switch: None };
    let result = flip(&mut desktop, config, mapping);
    let switch = desktop.switch;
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
    input.finish(switch);
    clipboard.restore(snapshot);
}

struct LinuxDesktop<'a> {
    input: &'a mut dyn Input,
    clipboard: &'a mut Clipboard,
    /// Switch the layout at the end, when the app has handled the paste.
    switch: Option<Direction>,
}

impl Desktop for LinuxDesktop<'_> {
    fn copy_selection(&mut self) -> Option<String> {
        self.clipboard.expect_copy();
        self.input.copy().ok()?;
        self.clipboard.wait_for_copy(COPY_TIMEOUT)
    }

    fn select_to_line_start(&mut self) -> Result<(), String> {
        self.input.select_to_line_start()
    }

    fn shrink_selection(&mut self, chars: usize) {
        let _ = self.input.shrink_selection(chars);
    }

    fn paste(&mut self, text: &str) -> Result<(), String> {
        if !self.clipboard.set_text(text) {
            return Err("could not take over the clipboard".into());
        }
        self.input.paste()
    }

    fn direction_hint(&self) -> Direction {
        if self.input.persian_active() {
            Direction::FaToEn
        } else {
            Direction::EnToFa
        }
    }

    fn switch_layout(&mut self, dir: Direction) {
        self.switch = Some(dir);
    }
}

/// Keys and layouts on X11.
pub struct X11Input<'a> {
    x: &'a X,
    keyboard: &'a Keyboard,
    hotkey: &'a Hotkey,
    /// The layout that was active when the hotkey was pressed.
    group: Option<u8>,
}

impl<'a> X11Input<'a> {
    pub fn new(x: &'a X, keyboard: &'a Keyboard, hotkey: &'a Hotkey) -> Self {
        X11Input { x, keyboard, hotkey, group: None }
    }
}

impl Input for X11Input<'_> {
    fn wait_for_release(&mut self, _clipboard: &mut Clipboard) -> bool {
        if !self.keyboard.wait_for_release(self.x, self.hotkey, RELEASE_TIMEOUT) {
            return false;
        }
        // Not every app understands Ctrl+C and Ctrl+V with a Persian layout.
        self.group = keyboard::active_group(self.x);
        if let Some(english) = self.keyboard.english {
            keyboard::lock_group(self.x, english);
        }
        true
    }

    fn copy(&mut self) -> Result<(), String> {
        keyboard::send_chord(self.x, self.keyboard.press.control, self.keyboard.press.c, 1)
    }

    fn paste(&mut self) -> Result<(), String> {
        keyboard::send_chord(self.x, self.keyboard.press.control, self.keyboard.press.v, 1)
    }

    fn select_to_line_start(&mut self) -> Result<(), String> {
        keyboard::send_chord(self.x, self.keyboard.press.shift, self.keyboard.press.home, 1)
    }

    fn shrink_selection(&mut self, chars: usize) -> Result<(), String> {
        keyboard::send_chord(self.x, self.keyboard.press.shift, self.keyboard.press.right, chars)
    }

    fn persian_active(&self) -> bool {
        self.group.is_some() && self.group == self.keyboard.persian
    }

    fn finish(&mut self, switch: Option<Direction>) {
        let target = switch.and_then(|dir| self.keyboard.target(dir));
        if let Some(group) = target.or(self.group) {
            keyboard::lock_group(self.x, group);
        }
    }
}
