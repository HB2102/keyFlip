//! A virtual keyboard made with the kernel's uinput device. Wayland has no way
//! for an app to press keys, so this is used there. KeyFlip only writes to the
//! device: it cannot see what is typed on the real keyboard.

use std::ffi::{c_int, c_ulong};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::time::Duration;

const DEVICE: &str = "/dev/uinput";

/// GNOME tells apps which modifiers are held *now*, not when the key was pressed.
/// If a whole shortcut arrives while it is busy, Ctrl is already up again when it
/// passes the key on, and the app sees the key alone. So we don't rush.
const MODIFIER_PAUSE: Duration = Duration::from_millis(20);

/// Key codes from linux/input-event-codes.h.
pub const KEY_TAB: u16 = 15;
pub const KEY_LEFTCTRL: u16 = 29;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_C: u16 = 46;
pub const KEY_V: u16 = 47;
pub const KEY_LEFTALT: u16 = 56;
pub const KEY_SPACE: u16 = 57;
pub const KEY_HOME: u16 = 102;
pub const KEY_LEFT: u16 = 105;
pub const KEY_RIGHT: u16 = 106;
pub const KEY_INSERT: u16 = 110;
pub const KEY_LEFTMETA: u16 = 125;
/// Arrives as XF86Launch9, a key real keyboards don't have.
pub const KEY_F18: u16 = 188;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const BUS_VIRTUAL: u16 = 6;

// From linux/uinput.h.
const UI_DEV_CREATE: c_ulong = 0x5501;
const UI_DEV_SETUP: c_ulong = 0x405C_5503;
const UI_SET_EVBIT: c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: c_ulong = 0x4004_5565;

#[repr(C)]
struct UinputSetup {
    bus: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; 80],
    max_effects: u32,
}

#[cfg(target_env = "musl")]
type Request = c_int;
#[cfg(not(target_env = "musl"))]
type Request = c_ulong;

extern "C" {
    fn ioctl(fd: c_int, request: Request, ...) -> c_int;
}

fn check(result: c_int) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The device exists until this is dropped.
pub struct VirtualKeyboard(File);

impl VirtualKeyboard {
    pub fn new() -> io::Result<Self> {
        let file = OpenOptions::new().write(true).open(DEVICE)?;
        let fd = file.as_raw_fd();
        let mut setup = UinputSetup {
            bus: BUS_VIRTUAL,
            vendor: 0,
            product: 0,
            version: 1,
            name: [0; 80],
            max_effects: 0,
        };
        let name = b"KeyFlip virtual keyboard";
        setup.name[..name.len()].copy_from_slice(name);
        unsafe {
            check(ioctl(fd, UI_SET_EVBIT as Request, EV_KEY as c_int))?;
            // udev only sees a keyboard in a device that has all the usual keys.
            for key in (1..=KEY_LEFTMETA).chain([KEY_F18]) {
                check(ioctl(fd, UI_SET_KEYBIT as Request, key as c_int))?;
            }
            check(ioctl(fd, UI_DEV_SETUP as Request, &setup as *const UinputSetup))?;
            check(ioctl(fd, UI_DEV_CREATE as Request))?;
        }
        Ok(VirtualKeyboard(file))
    }

    /// Holds `modifiers` and taps `key` `times` times.
    pub fn chord(&mut self, modifiers: &[u16], key: u16, times: usize) -> Result<(), String> {
        self.send(modifiers.iter().map(|&m| (m, true)))?;
        if !modifiers.is_empty() {
            std::thread::sleep(MODIFIER_PAUSE);
        }
        let taps = self.send((0..times).flat_map(|_| [(key, true), (key, false)]));
        if !modifiers.is_empty() {
            std::thread::sleep(MODIFIER_PAUSE);
        }
        // Never leave a modifier pressed.
        self.send(modifiers.iter().rev().map(|&m| (m, false)))?;
        taps
    }

    fn send(&mut self, keys: impl Iterator<Item = (u16, bool)>) -> Result<(), String> {
        let mut events = Vec::new();
        for (key, down) in keys {
            push_key(&mut events, key, down);
        }
        self.0.write_all(&events).map_err(|e| format!("cannot simulate keys: {e}"))
    }
}

fn push_key(events: &mut Vec<u8>, key: u16, down: bool) {
    push_event(events, EV_KEY, key, down as i32);
    push_event(events, EV_SYN, 0, 0);
}

/// Appends a `struct input_event`. The kernel fills in the time.
fn push_event(events: &mut Vec<u8>, type_: u16, code: u16, value: i32) {
    events.extend_from_slice(&[0; 2 * size_of::<c_ulong>()]);
    events.extend_from_slice(&type_.to_ne_bytes());
    events.extend_from_slice(&code.to_ne_bytes());
    events.extend_from_slice(&value.to_ne_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_the_kernel() {
        assert_eq!(size_of::<UinputSetup>(), 92); // encoded in UI_DEV_SETUP
        let mut events = Vec::new();
        push_key(&mut events, KEY_SPACE, true);
        assert_eq!(events.len(), 2 * 24);
        assert_eq!(events[16..24], [1, 0, 57, 0, 1, 0, 0, 0]);
    }
}
