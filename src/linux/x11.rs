//! The X11 connection, our hidden window and the atoms we use.

use std::sync::Arc;

use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, PropMode, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        CLIPBOARD,
        CLIPBOARD_MANAGER,
        SAVE_TARGETS,
        TARGETS,
        MULTIPLE,
        TIMESTAMP,
        DELETE,
        INSERT_SELECTION,
        INSERT_PROPERTY,
        ATOM_PAIR,
        INCR,
        UTF8_STRING,
        TEXT,
        TEXT_PLAIN: b"text/plain",
        TEXT_PLAIN_UTF8: b"text/plain;charset=utf-8",
        IMAGE_PNG: b"image/png",
        WEB_CUSTOM_DATA: b"chromium/x-web-custom-data",
        PASSWORD_HINT: b"x-kde-passwordManagerHint",
        _NET_ACTIVE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        KEYFLIP_DATA,
        KEYFLIP_COMMAND,
        KEYFLIP_INSTANCE,
    }
}

pub type Error = Box<dyn std::error::Error>;

/// The core keyboard, as a device for XKB requests.
pub const CORE_KEYBOARD: u16 = 0x100;

pub struct X {
    /// Shared with the tray thread, which posts commands to the main loop.
    pub conn: Arc<RustConnection>,
    pub root: Window,
    /// Never shown; owns the clipboard and receives our messages.
    pub window: Window,
    pub atoms: Atoms,
}

impl X {
    pub fn connect() -> Result<X, Error> {
        let (conn, screen) = RustConnection::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;

        let window = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            -1,
            -1,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        conn.change_property8(PropMode::REPLACE, window, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"KeyFlip")?;
        Ok(X { conn: Arc::new(conn), root, window, atoms })
    }

    /// Checks the extensions and subscribes to the events of the main loop.
    pub fn listen(&self) -> Result<(), Error> {
        self.conn.xtest_get_version(2, 2)?.reply()?;
        self.conn.xfixes_query_version(5, 0)?.reply()?;
        if !self.conn.xkb_use_extension(1, 0)?.reply()?.supported {
            return Err("the X server has no XKB extension".into());
        }
        self.conn.xfixes_select_selection_input(
            self.window,
            self.atoms.CLIPBOARD,
            SelectionEventMask::SET_SELECTION_OWNER,
        )?;
        self.conn.xkb_select_events(
            CORE_KEYBOARD,
            xkb::EventType::from(0u16),
            xkb::EventType::NEW_KEYBOARD_NOTIFY | xkb::EventType::MAP_NOTIFY,
            xkb::MapPart::KEY_SYMS,
            xkb::MapPart::KEY_SYMS,
            &xkb::SelectEventsAux::new(),
        )?;
        // The active layout, but not modifiers: those change with every Shift.
        self.conn.xkb_select_events(
            CORE_KEYBOARD,
            xkb::EventType::from(0u16),
            xkb::EventType::from(0u16),
            xkb::MapPart::from(0u8),
            xkb::MapPart::from(0u8),
            &xkb::SelectEventsAux::new().state_notify(xkb::SelectEventsAuxStateNotify {
                affect_state: xkb::StatePart::GROUP_LOCK,
                state_details: xkb::StatePart::GROUP_LOCK,
            }),
        )?;
        self.watch_properties(self.root, true);
        Ok(())
    }

    /// Starts or stops reporting property changes of another client's window.
    pub fn watch_properties(&self, window: Window, on: bool) {
        let mask = if on { EventMask::PROPERTY_CHANGE } else { EventMask::NO_EVENT };
        let _ = self
            .conn
            .change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(mask));
        let _ = self.conn.flush();
    }

    /// Becomes the one KeyFlip of this display. Returns false if one is running.
    pub fn acquire_single_instance(&self) -> Result<bool, Error> {
        self.conn.grab_server()?; // makes the check and the claim one step
        let free = self.running_instance() == NONE;
        if free {
            self.conn.set_selection_owner(self.window, self.atoms.KEYFLIP_INSTANCE, CURRENT_TIME)?;
        }
        self.conn.ungrab_server()?;
        self.conn.flush()?;
        Ok(free)
    }

    /// The window of the running KeyFlip, or `NONE`.
    pub fn running_instance(&self) -> Window {
        self.selection_owner(self.atoms.KEYFLIP_INSTANCE)
    }

    pub fn selection_owner(&self, selection: Atom) -> Window {
        self.conn
            .get_selection_owner(selection)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map_or(NONE, |reply| reply.owner)
    }

    /// A list property such as `_NET_WM_STATE`; empty if it isn't set.
    pub fn property32(&self, window: Window, property: Atom) -> Vec<u32> {
        self.conn
            .get_property(false, window, property, AtomEnum::ANY, 0, 1024)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().map(|values| values.collect()))
            .unwrap_or_default()
    }

    /// A text property such as `WM_CLASS`; empty if it isn't set.
    pub fn property8(&self, window: Window, property: Atom) -> Vec<u8> {
        self.conn
            .get_property(false, window, property, AtomEnum::ANY, 0, 1024)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map_or(Vec::new(), |reply| reply.value)
    }
}

/// Posts a command number to a KeyFlip window; its main loop handles it.
pub fn post_command(conn: &RustConnection, window: Window, message: Atom, command: u32) {
    let event = ClientMessageEvent::new(32, window, message, [command, 0, 0, 0, 0]);
    let _ = conn.send_event(false, window, EventMask::NO_EVENT, event);
    let _ = conn.flush();
}
