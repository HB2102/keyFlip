//! Tray icon and menu (StatusNotifierItem, over D-Bus). It runs in a thread of
//! its own and posts commands to the main loop.

use std::sync::Arc;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Icon, OfflineReason, ToolTip};
use x11rb::protocol::xproto::{Atom, Window};
use x11rb::rust_connection::RustConnection;

use super::x11::{post_command, X};
use super::{autostart, Command};
use crate::log;

/// The icon in several sizes, as raw ARGB (made by tools/make_icons.py).
const ICON: &[u8] = include_bytes!("../../assets/tray-linux.argb");
const ICON_SIZES: [usize; 3] = [22, 32, 48];

pub struct Tray(Option<Handle<Item>>);

impl Tray {
    /// Never fails: KeyFlip also works on desktops without a tray.
    pub fn new(x: &X, tooltip: String) -> Tray {
        let item = Item {
            conn: x.conn.clone(),
            window: x.window,
            message: x.atoms.KEYFLIP_COMMAND,
            tooltip,
            paused: false,
            autostart: autostart::is_enabled(),
        };
        // The desktop's tray may start later than we do.
        match item.assume_sni_available(true).spawn() {
            Ok(handle) => Tray(Some(handle)),
            Err(e) => {
                log!("no tray icon: {e}");
                Tray(None)
            }
        }
    }

    pub fn update(&self, tooltip: String, paused: bool) {
        if let Some(handle) = &self.0 {
            handle.update(|item| {
                item.tooltip = tooltip;
                item.paused = paused;
                item.autostart = autostart::is_enabled();
            });
        }
    }

    pub fn remove(&self) {
        if let Some(handle) = &self.0 {
            handle.shutdown().wait();
        }
    }
}

struct Item {
    conn: Arc<RustConnection>,
    window: Window,
    message: Atom,
    tooltip: String,
    paused: bool,
    autostart: bool,
}

impl Item {
    fn post(&self, command: Command) {
        post_command(&self.conn, self.window, self.message, command as u32);
    }

    fn entry(label: &str, command: Command) -> MenuItem<Self> {
        StandardItem {
            label: label.into(),
            activate: Box::new(move |item: &mut Self| item.post(command)),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for Item {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "keyflip".into()
    }

    fn title(&self) -> String {
        "KeyFlip".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        icons(self.paused)
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: self.tooltip.clone(), ..Default::default() }
    }

    fn menu_about_to_show(&mut self) {
        // Settings are re-read whenever the menu is opened (no file watcher).
        self.autostart = autostart::is_enabled();
        self.post(Command::ReloadSettings);
    }

    fn watcher_offline(&self, _reason: OfflineReason) -> bool {
        log!("the desktop has no tray at the moment");
        true // keep waiting for one
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem { label: self.tooltip.clone(), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
            Self::entry(if self.paused { "Resume" } else { "Pause" }, Command::TogglePause),
            CheckmarkItem {
                label: "Start with the desktop".into(),
                checked: self.autostart,
                activate: Box::new(|item: &mut Self| item.post(Command::ToggleAutostart)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            Self::entry("Open settings", Command::OpenSettings),
            Self::entry("Reload settings & layouts", Command::ReloadAll),
            Self::entry("Open log folder", Command::OpenLogFolder),
            MenuItem::Separator,
            Self::entry("About KeyFlip", Command::About),
            Self::entry("Exit", Command::Exit),
        ]
    }
}

fn icons(paused: bool) -> Vec<Icon> {
    let mut rest = ICON;
    ICON_SIZES
        .iter()
        .map(|&size| {
            let (pixels, tail) = rest.split_at(size * size * 4);
            rest = tail;
            let mut data = pixels.to_vec();
            if paused {
                // Dimmed: 40% of the opacity.
                data.iter_mut().step_by(4).for_each(|alpha| *alpha = (*alpha as u16 * 2 / 5) as u8);
            }
            Icon { width: size as i32, height: size as i32, data }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_file_has_all_sizes() {
        assert_eq!(ICON.len(), ICON_SIZES.iter().map(|s| s * s * 4).sum::<usize>());
        assert_eq!(icons(true).len(), ICON_SIZES.len());
    }
}
