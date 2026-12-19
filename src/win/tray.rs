//! Notification-area icon and its context menu (raw `Shell_NotifyIconW`).

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu,
    GetCursorPos, GetSystemMetrics, PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON,
    LR_DEFAULTCOLOR, MF_CHECKED, MF_SEPARATOR, MF_STRING, SM_CXSMICON, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

/// Message the tray icon sends to our window.
pub const WM_TRAY: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;

static ICON_DARK: &[u8] = include_bytes!("../../assets/tray-dark.ico");
static ICON_DARK_PAUSED: &[u8] = include_bytes!("../../assets/tray-dark-paused.ico");
static ICON_LIGHT: &[u8] = include_bytes!("../../assets/tray-light.ico");
static ICON_LIGHT_PAUSED: &[u8] = include_bytes!("../../assets/tray-light-paused.ico");

/// Picks the best image for `size` from `.ico` file bytes and creates an icon.
fn icon_from_ico(bytes: &[u8], size: i32) -> Option<HICON> {
    let rd16 = |o: usize| bytes.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let rd32 = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let count = rd16(4)? as usize;
    // (width, offset, length) of each image; width 0 means 256.
    let mut best: Option<(i32, usize, usize)> = None;
    for i in 0..count {
        let entry = 6 + i * 16;
        let width = match *bytes.get(entry)? {
            0 => 256,
            w => w as i32,
        };
        let len = rd32(entry + 8)? as usize;
        let offset = rd32(entry + 12)? as usize;
        // Prefer the smallest image that is at least `size`, else the largest.
        let better = match best {
            None => true,
            Some((bw, _, _)) => {
                if bw >= size {
                    width >= size && width < bw
                } else {
                    width > bw
                }
            }
        };
        if better {
            best = Some((width, offset, len));
        }
    }
    let (_, offset, len) = best?;
    let image = bytes.get(offset..offset + len)?;
    unsafe { CreateIconFromResourceEx(image, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR).ok() }
}

/// True when the taskbar uses the light theme (so the icon must be dark).
fn taskbar_is_light() -> bool {
    let mut value: u32 = 0;
    let mut size = 4u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    err.is_ok() && value != 0
}

fn copy_wide(dst: &mut [u16], text: &str) {
    let max = dst.len() - 1;
    let mut n = 0;
    for (slot, unit) in dst.iter_mut().zip(text.encode_utf16().take(max)) {
        *slot = unit;
        n += 1;
    }
    dst[n] = 0;
}

pub struct Tray {
    hwnd: HWND,
    normal: Option<HICON>,
    paused: Option<HICON>,
    added: bool,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        let mut tray = Tray { hwnd, normal: None, paused: None, added: false };
        tray.load_icons();
        tray
    }

    /// (Re)loads the icons for the current taskbar theme and DPI.
    pub fn load_icons(&mut self) {
        self.destroy_icons();
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let (normal, paused) = if taskbar_is_light() {
            (ICON_LIGHT, ICON_LIGHT_PAUSED)
        } else {
            (ICON_DARK, ICON_DARK_PAUSED)
        };
        self.normal = icon_from_ico(normal, size);
        self.paused = icon_from_ico(paused, size);
    }

    fn destroy_icons(&mut self) {
        for icon in [self.normal.take(), self.paused.take()].into_iter().flatten() {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            ..Default::default()
        }
    }

    fn icon_data(&self, tooltip: &str, paused: bool) -> NOTIFYICONDATAW {
        let mut nid = self.data();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = if paused { self.paused } else { self.normal }.unwrap_or_default();
        copy_wide(&mut nid.szTip, tooltip);
        nid
    }

    /// Adds the icon (or re-adds it after Explorer restarted).
    pub fn show(&mut self, tooltip: &str, paused: bool) {
        let nid = self.icon_data(tooltip, paused);
        unsafe {
            if self.added {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            }
            self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    pub fn update(&mut self, tooltip: &str, paused: bool) {
        if !self.added {
            self.show(tooltip, paused);
            return;
        }
        let nid = self.icon_data(tooltip, paused);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    /// Shows a balloon / toast. KeyFlip uses this exactly once, when the
    /// hotkey can't be registered.
    pub fn balloon(&self, title: &str, text: &str) {
        let mut nid = self.data();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_WARNING | NIIF_NOSOUND;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn remove(&mut self) {
        if self.added {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            }
            self.added = false;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        self.destroy_icons();
    }
}

/// Context-menu commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    TogglePause = 1,
    ToggleAutostart,
    OpenSettings,
    Reload,
    OpenLogFolder,
    About,
    Exit,
}

impl Command {
    fn from_id(id: i32) -> Option<Command> {
        use Command::*;
        [TogglePause, ToggleAutostart, OpenSettings, Reload, OpenLogFolder, About, Exit]
            .into_iter()
            .find(|c| *c as i32 == id)
    }
}

/// Shows the context menu at the cursor and returns the chosen command.
/// This runs a modal loop: callers must not hold borrowed state across it.
pub fn show_menu(hwnd: HWND, paused: bool, autostart: bool) -> Option<Command> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let item = |flags, cmd: Command, text: PCWSTR| {
            let _ = AppendMenuW(menu, MF_STRING | flags, cmd as usize, text);
        };
        let none = Default::default();
        item(none, Command::TogglePause, if paused { w!("Resume") } else { w!("Pause") });
        item(if autostart { MF_CHECKED } else { none }, Command::ToggleAutostart, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        item(none, Command::OpenSettings, w!("Open settings"));
        item(none, Command::Reload, w!("Reload settings && layouts"));
        item(none, Command::OpenLogFolder, w!("Open log folder"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        item(none, Command::About, w!("About"));
        item(none, Command::Exit, w!("Exit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        Command::from_id(id.0)
    }
}
