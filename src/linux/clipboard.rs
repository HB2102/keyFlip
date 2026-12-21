//! The X11 clipboard.
//!
//! X has no clipboard storage: the app that copied something owns the CLIPBOARD
//! selection and hands the data to whoever asks. To restore the clipboard after
//! a flip, KeyFlip fetches the data beforehand and then offers it itself until
//! another app copies something.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, EventMask, PropMode, Property, SelectionNotifyEvent,
    SelectionRequestEvent, Window, SELECTION_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::{CURRENT_TIME, NONE};

use super::x11::X;
use super::Command;

/// How long another app may take to answer a request for its data.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
/// Limits for saving the clipboard, so that the hotkey stays responsive.
const SAVE_TIMEOUT: Duration = Duration::from_millis(1500);
const SAVE_MAX_BYTES: usize = 64 * 1024 * 1024;
/// Larger data is sent in pieces (the INCR protocol).
const CHUNK_BYTES: usize = 256 * 1024;
/// Pause between two looks at the event queue while a flip is running.
const PUMP_INTERVAL: Duration = Duration::from_millis(2);

/// Clipboard data in one format.
struct Format {
    target: Atom,
    type_: Atom,
    /// Bits per item: 8, 16 or 32.
    bits: u8,
    data: Rc<Vec<u8>>,
}

/// The saved clipboard. Cloning is cheap.
#[derive(Clone)]
pub struct Snapshot(Rc<Vec<Format>>);

impl Snapshot {
    pub fn format_count(&self) -> usize {
        self.0.len()
    }
}

/// A transfer in pieces to another app.
struct Transfer {
    requestor: Window,
    property: Atom,
    type_: Atom,
    bits: u8,
    data: Rc<Vec<u8>>,
    sent: usize,
}

pub struct Clipboard {
    x: Rc<X>,
    /// What we offer while we own the clipboard.
    offered: Option<Snapshot>,
    transfers: Vec<Transfer>,
    /// Another app has copied something since the last `expect_copy`.
    copied: bool,
    /// The clipboard no longer has the content it had at the last `save`.
    disturbed: bool,
    /// Another app has fetched what we offer since the last `wait_for_fetch`.
    fetched: bool,
    /// Events that arrived during a flip and belong to the main loop.
    deferred: VecDeque<Event>,
}

impl Clipboard {
    pub fn new(x: Rc<X>) -> Self {
        Clipboard {
            x,
            offered: None,
            transfers: Vec::new(),
            copied: false,
            disturbed: false,
            fetched: false,
            deferred: VecDeque::new(),
        }
    }

    /// The next event for the main loop, if there is one already.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.deferred.pop_front().or_else(|| self.x.conn.poll_for_event().ok().flatten())
    }

    /// Handles clipboard events. Returns true if `event` was one.
    pub fn handle(&mut self, event: &Event) -> bool {
        let clipboard = self.x.atoms.CLIPBOARD;
        match event {
            Event::SelectionRequest(request) => self.answer(request),
            Event::SelectionClear(e) if e.selection == clipboard => {
                // Ignore it if we have taken the clipboard back in the meantime.
                if self.x.selection_owner(clipboard) != self.x.window {
                    self.offered = None;
                }
            }
            Event::XfixesSelectionNotify(e) if e.selection == clipboard => {
                if e.owner != self.x.window && e.owner != NONE {
                    self.copied = true;
                    self.disturbed = true;
                }
            }
            Event::PropertyNotify(e) if e.window != self.x.window && e.state == Property::DELETE => {
                return self.continue_transfer(e.window, e.atom);
            }
            _ => return false,
        }
        true
    }

    /// Handles events until `done` returns something, for at most `timeout`.
    /// `done` sees every event, and `None` when the queue is empty.
    fn pump<T>(
        &mut self,
        timeout: Duration,
        mut done: impl FnMut(&Self, Option<&Event>) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            while let Ok(Some(event)) = self.x.conn.poll_for_event() {
                let handled = self.handle(&event);
                if let Some(result) = done(self, Some(&event)) {
                    return Some(result);
                }
                if !handled && !self.is_hotkey(&event) {
                    self.deferred.push_back(event);
                }
            }
            if let Some(result) = done(self, None) {
                return Some(result);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(PUMP_INTERVAL);
        }
    }

    /// Presses of the hotkey during a flip are dropped.
    fn is_hotkey(&self, event: &Event) -> bool {
        match event {
            Event::KeyPress(_) | Event::KeyRelease(_) => true,
            Event::ClientMessage(e) if e.type_ == self.x.atoms.KEYFLIP_COMMAND => {
                let command = e.data.as_data32()[0];
                command == Command::Flip as u32 || command == Command::Released as u32
            }
            _ => false,
        }
    }

    /// Waits for a command posted by another `keyflip` process.
    pub fn wait_for_command(&mut self, command: u32, timeout: Duration) -> bool {
        let message = self.x.atoms.KEYFLIP_COMMAND;
        self.pump(timeout, |_, event| match event {
            Some(Event::ClientMessage(e)) if e.type_ == message && e.data.as_data32()[0] == command => {
                Some(())
            }
            _ => None,
        })
        .is_some()
    }

    /// Waits, while still serving the clipboard.
    pub fn sleep(&mut self, duration: Duration) {
        self.pump(duration, |_, _| None::<()>);
    }

    /// Waits until another app fetches the offered text, once per call.
    pub fn wait_for_fetch(&mut self, timeout: Duration) -> bool {
        self.pump(timeout, |this, _| this.fetched.then_some(())).is_some()
            && std::mem::take(&mut self.fetched)
    }

    /// Forgets earlier copies; call right before asking an app to copy.
    pub fn expect_copy(&mut self) {
        self.sleep(Duration::ZERO);
        self.copied = false;
    }

    /// Waits for another app to copy something and returns its text. `None` if
    /// nothing was copied, or only the line an editor copies without a selection.
    pub fn wait_for_copy(&mut self, timeout: Duration) -> Option<String> {
        self.pump(timeout, |this, _| this.copied.then_some(()))?;
        let targets = self.targets()?;
        let atoms = self.x.atoms;
        if targets.contains(&atoms.WEB_CUSTOM_DATA) {
            let custom = self.fetch(atoms.WEB_CUSTOM_DATA)?;
            if is_empty_selection_copy(&custom.data) {
                return None;
            }
        }
        for target in [atoms.UTF8_STRING, atoms.TEXT_PLAIN_UTF8] {
            if targets.contains(&target) {
                let format = self.fetch(target)?;
                let text = String::from_utf8(format.data.to_vec()).ok()?;
                return (!text.is_empty()).then_some(text);
            }
        }
        // STRING is Latin-1.
        let format = self.fetch(AtomEnum::STRING.into())?;
        (!format.data.is_empty()).then(|| format.data.iter().map(|&b| b as char).collect())
    }

    /// Fetches the clipboard content. `None` if its owner doesn't answer.
    pub fn save(&mut self) -> Option<Snapshot> {
        self.sleep(Duration::ZERO);
        self.disturbed = false;
        let owner = self.x.selection_owner(self.x.atoms.CLIPBOARD);
        if owner == NONE {
            return Some(Snapshot(Rc::new(Vec::new())));
        }
        if owner == self.x.window {
            return self.offered.clone();
        }
        let deadline = Instant::now() + SAVE_TIMEOUT;
        let targets = self.targets()?;
        let mut formats = Vec::new();
        let mut bytes = 0;
        for target in self.worth_saving(&targets) {
            if Instant::now() > deadline || bytes > SAVE_MAX_BYTES {
                break;
            }
            if let Some(format) = self.fetch(target) {
                bytes += format.data.len();
                formats.push(format);
            }
        }
        if formats.is_empty() && !targets.is_empty() {
            return None;
        }
        Some(Snapshot(Rc::new(formats)))
    }

    /// Puts the saved content back, unless the clipboard wasn't touched.
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.sleep(Duration::ZERO);
        if !self.disturbed {
            return;
        }
        if snapshot.0.is_empty() {
            self.offered = None;
            let _ = self.x.conn.set_selection_owner(NONE, self.x.atoms.CLIPBOARD, CURRENT_TIME);
            let _ = self.x.conn.flush();
        } else {
            self.offer(snapshot);
        }
    }

    /// Offers `text` to the other apps. Returns false if that failed.
    pub fn set_text(&mut self, text: &str) -> bool {
        let atoms = self.x.atoms;
        let data = Rc::new(text.as_bytes().to_vec());
        let formats = [atoms.UTF8_STRING, atoms.TEXT_PLAIN_UTF8, atoms.TEXT_PLAIN, atoms.TEXT]
            .into_iter()
            .map(|target| Format {
                target,
                type_: if target == atoms.TEXT { atoms.UTF8_STRING } else { target },
                bits: 8,
                data: data.clone(),
            })
            .collect();
        self.disturbed = true;
        self.offer(Snapshot(Rc::new(formats)))
    }

    /// Before exiting: lets the desktop's clipboard manager keep our content,
    /// which would disappear together with our window.
    pub fn hand_over(&mut self) {
        let x = self.x.clone();
        let manager = x.atoms.CLIPBOARD_MANAGER;
        if self.offered.is_none()
            || x.selection_owner(x.atoms.CLIPBOARD) != x.window
            || x.selection_owner(manager) == NONE
        {
            return;
        }
        let save = x.atoms.SAVE_TARGETS;
        let _ = x.conn.convert_selection(x.window, manager, save, x.atoms.KEYFLIP_DATA, CURRENT_TIME);
        let _ = x.conn.flush();
        self.pump(Duration::from_secs(1), |_, event| match event {
            Some(Event::SelectionNotify(e)) if e.selection == manager => Some(()),
            _ => None,
        });
    }

    fn offer(&mut self, content: Snapshot) -> bool {
        self.offered = Some(content);
        self.fetched = false;
        let clipboard = self.x.atoms.CLIPBOARD;
        let _ = self.x.conn.set_selection_owner(self.x.window, clipboard, CURRENT_TIME);
        self.x.selection_owner(clipboard) == self.x.window
    }

    // ---- Asking other apps for data ----

    fn targets(&mut self) -> Option<Vec<Atom>> {
        let reply = self.fetch(self.x.atoms.TARGETS)?;
        let (atoms, _) = reply.data.as_chunks::<4>();
        Some(atoms.iter().map(|b| u32::from_ne_bytes(*b)).collect())
    }

    /// Drops the targets that aren't data. Apps offer an image in many formats
    /// and encode each on request, which is slow: one of them is enough.
    fn worth_saving(&self, targets: &[Atom]) -> Vec<Atom> {
        let a = &self.x.atoms;
        let not_data = [
            a.TARGETS,
            a.MULTIPLE,
            a.TIMESTAMP,
            a.SAVE_TARGETS,
            a.DELETE,
            a.INSERT_SELECTION,
            a.INSERT_PROPERTY,
            a.PASSWORD_HINT,
        ];
        let mut has_image = targets.contains(&a.IMAGE_PNG);
        let mut keep = Vec::new();
        for &target in targets {
            if not_data.contains(&target) || keep.contains(&target) {
                continue;
            }
            if target != a.IMAGE_PNG && self.is_image(target) {
                if has_image {
                    continue;
                }
                has_image = true;
            }
            keep.push(target);
        }
        keep
    }

    fn is_image(&self, target: Atom) -> bool {
        self.x
            .conn
            .get_atom_name(target)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|reply| {
                reply.name.starts_with(b"image/")
                    || matches!(reply.name.as_slice(), b"PIXMAP" | b"BITMAP")
            })
    }

    /// Asks the clipboard owner for its data in one format.
    fn fetch(&mut self, target: Atom) -> Option<Format> {
        let x = self.x.clone();
        let property = x.atoms.KEYFLIP_DATA;
        x.conn.delete_property(x.window, property).ok()?;
        x.conn
            .convert_selection(x.window, x.atoms.CLIPBOARD, target, property, CURRENT_TIME)
            .ok()?;
        x.conn.flush().ok()?;
        let answer = self.pump(ANSWER_TIMEOUT, |_, event| match event {
            Some(Event::SelectionNotify(e)) if e.target == target => Some(e.property),
            _ => None,
        })?;
        if answer == NONE {
            return None;
        }
        let first = self.take_property(property)?;
        if first.type_ != x.atoms.INCR {
            return Some(Format { target, ..first });
        }

        // In pieces: each one is announced by a property change, the last is empty.
        let mut data = Vec::new();
        let (mut type_, mut bits) = (target, 8);
        loop {
            self.pump(ANSWER_TIMEOUT, |_, event| match event {
                Some(Event::PropertyNotify(e))
                    if e.window == x.window && e.atom == property && e.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let piece = self.take_property(property)?;
            if piece.type_ == NONE {
                continue; // the announcement of a piece we have already taken
            }
            if piece.data.is_empty() {
                return Some(Format { target, type_, bits, data: Rc::new(data) });
            }
            (type_, bits) = (piece.type_, piece.bits);
            data.extend_from_slice(&piece.data);
            if data.len() > SAVE_MAX_BYTES {
                return None;
            }
        }
    }

    fn take_property(&self, property: Atom) -> Option<Format> {
        let reply = self
            .x
            .conn
            .get_property(true, self.x.window, property, AtomEnum::ANY, 0, u32::MAX / 4)
            .ok()?
            .reply()
            .ok()?;
        Some(Format {
            target: NONE,
            type_: reply.type_,
            bits: reply.format,
            data: Rc::new(reply.value),
        })
    }

    // ---- Answering other apps ----

    fn answer(&mut self, request: &SelectionRequestEvent) {
        // Old clients leave the property out and mean the target's name.
        let property = if request.property == NONE { request.target } else { request.property };
        let ok = request.selection == self.x.atoms.CLIPBOARD
            && if request.target == self.x.atoms.MULTIPLE {
                self.provide_multiple(request.requestor, property)
            } else {
                self.provide(request.requestor, property, request.target)
            };
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if ok { property } else { NONE },
        };
        let _ = self.x.conn.send_event(false, request.requestor, EventMask::NO_EVENT, reply);
        let _ = self.x.conn.flush();
    }

    /// Writes our content in the format `target` to another app's window.
    fn provide(&mut self, requestor: Window, property: Atom, target: Atom) -> bool {
        let atoms = self.x.atoms;
        let Some(content) = self.offered.clone() else { return false };
        if target == atoms.TARGETS {
            let mut targets = vec![atoms.TARGETS, atoms.MULTIPLE, atoms.PASSWORD_HINT];
            targets.extend(content.0.iter().map(|f| f.target));
            let bytes: Vec<u8> = targets.iter().flat_map(|t| t.to_ne_bytes()).collect();
            return self.write(requestor, property, AtomEnum::ATOM.into(), 32, &bytes);
        }
        if target == atoms.PASSWORD_HINT {
            // Asks clipboard managers not to keep this in their history.
            return self.write(requestor, property, target, 8, b"secret");
        }
        let Some(format) = content.0.iter().find(|f| f.target == target) else { return false };
        self.fetched = true;
        if format.data.len() <= CHUNK_BYTES {
            return self.write(requestor, property, format.type_, format.bits, &format.data);
        }
        self.x.watch_properties(requestor, true);
        self.transfers.retain(|t| t.requestor != requestor || t.property != property);
        self.transfers.push(Transfer {
            requestor,
            property,
            type_: format.type_,
            bits: format.bits,
            data: format.data.clone(),
            sent: 0,
        });
        let size = (format.data.len() as u32).to_ne_bytes();
        self.write(requestor, property, atoms.INCR, 32, &size)
    }

    /// Several formats in one request; failed ones are marked in the list.
    fn provide_multiple(&mut self, requestor: Window, property: Atom) -> bool {
        let mut pairs = self.x.property32(requestor, property);
        for [target, property] in pairs.as_chunks_mut::<2>().0 {
            if !self.provide(requestor, *property, *target) {
                *property = NONE;
            }
        }
        let bytes: Vec<u8> = pairs.iter().flat_map(|a| a.to_ne_bytes()).collect();
        !pairs.is_empty() && self.write(requestor, property, self.x.atoms.ATOM_PAIR, 32, &bytes)
    }

    fn write(&self, window: Window, property: Atom, type_: Atom, bits: u8, data: &[u8]) -> bool {
        let items = data.len() / (bits as usize / 8).max(1);
        self.x
            .conn
            .change_property(PropMode::REPLACE, window, property, type_, bits, items as u32, data)
            .is_ok_and(|cookie| cookie.check().is_ok())
    }

    /// The other app has read a piece: send the next one. An empty piece ends
    /// the transfer.
    fn continue_transfer(&mut self, window: Window, property: Atom) -> bool {
        let Some(i) =
            self.transfers.iter().position(|t| t.requestor == window && t.property == property)
        else {
            return false;
        };
        let t = &mut self.transfers[i];
        let range = t.sent..(t.sent + CHUNK_BYTES).min(t.data.len());
        t.sent = range.end;
        let (type_, bits, data) = (t.type_, t.bits, t.data.clone());
        let last = range.is_empty();
        if !self.write(window, property, type_, bits, &data[range]) || last {
            self.transfers.remove(i);
        }
        true
    }
}

/// VS Code and other Monaco editors copy the whole line when nothing is
/// selected, and say so in their (UTF-16) metadata.
fn is_empty_selection_copy(custom_data: &[u8]) -> bool {
    let needle: Vec<u8> =
        "\"isFromEmptySelection\":true".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    custom_data.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::is_empty_selection_copy;

    #[test]
    fn detects_line_copies() {
        let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() };
        assert!(is_empty_selection_copy(&utf16("x{\"isFromEmptySelection\":true,")));
        assert!(!is_empty_selection_copy(&utf16("x{\"isFromEmptySelection\":false,")));
        assert!(!is_empty_selection_copy(b""));
    }
}
