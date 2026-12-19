//! KeyFlip: fixes text typed with the wrong keyboard layout (Persian <-> English).
//!
//! The process is a hidden window with a tray icon, blocked in a Win32 message
//! loop. It only wakes up for the global hotkey, tray clicks and foreground
//! window changes; there are no timers or polling loops while idle.

#![windows_subsystem = "windows"]

mod autostart;
mod clipboard;
mod config;
mod convert;
mod flip;
mod gamemode;
mod hotkey;
mod input;
mod layouts;
mod log;
mod tray;
mod wait;

use std::cell::RefCell;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{AssocQueryStringW, ShellExecuteW, ASSOCF_NONE, ASSOCSTR_EXECUTABLE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, MessageBoxW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, TranslateMessage, MB_ICONINFORMATION,
    MB_OK, MSG, SW_SHOWNORMAL, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONUP, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use config::Config;
use gamemode::{ForegroundHook, WM_FOREGROUND_CHANGED};
use hotkey::Hotkey;
use layouts::Layouts;
use tray::{Command, Tray, WM_TRAY};

const APP_NAME: &str = "KeyFlip";

struct App {
    hwnd: HWND,
    config: Config,
    hotkey: Hotkey,
    layouts: Layouts,
    tray: Tray,
    /// Hotkey currently registered with Windows.
    registered: bool,
    /// Paused from the tray menu.
    paused: bool,
    /// Released because a fullscreen/excluded app is in front (game mode).
    suspended: bool,
    _hook: Option<ForegroundHook>,
    /// The "hotkey in use" balloon has been shown (only ever once).
    warned: bool,
}

impl App {
    /// Registers or unregisters the hotkey to match the current state.
    fn sync_hotkey(&mut self) {
        let want = !self.paused && !self.suspended;
        if want && !self.registered {
            self.registered = hotkey::register(self.hwnd, &self.hotkey);
            if !self.registered {
                log!("hotkey {} is already in use by another app", self.hotkey.display());
                if !self.warned {
                    self.warned = true;
                    self.tray.balloon(
                        "KeyFlip: hotkey unavailable",
                        &format!(
                            "{} is already used by another app. Choose another hotkey in \
                             the settings (tray icon > Open settings).",
                            self.hotkey.display()
                        ),
                    );
                }
            }
        } else if !want && self.registered {
            hotkey::unregister(self.hwnd);
            self.registered = false;
        }
        self.update_tray();
    }

    fn tooltip(&self) -> String {
        if self.paused {
            format!("{APP_NAME} \u{2014} Paused")
        } else if self.suspended {
            format!("{APP_NAME} \u{2014} {} (off while a fullscreen app is in front)", self.hotkey.display())
        } else {
            format!("{APP_NAME} \u{2014} {}", self.hotkey.display())
        }
    }

    fn update_tray(&mut self) {
        let tooltip = self.tooltip();
        self.tray.update(&tooltip, self.paused);
    }

    /// Re-reads config.toml and applies changes; with `layouts`, also rebuilds
    /// the keyboard-layout mapping.
    fn reload(&mut self, layouts: bool) {
        let config = config::load().config;
        let hotkey = parse_hotkey(&config.hotkey);
        let layouts_changed = config.english_layout != self.config.english_layout
            || config.persian_layout != self.config.persian_layout;
        if hotkey != self.hotkey {
            log!("hotkey changed to {}", hotkey.display());
            if self.registered {
                hotkey::unregister(self.hwnd);
                self.registered = false;
            }
            self.hotkey = hotkey;
            self.warned = false;
        }
        self.config = config;
        if layouts || layouts_changed {
            self.layouts = load_layouts(&self.config);
        }
        self.sync_hotkey();
    }

    /// Game mode: decides whether the hotkey may stay registered while
    /// `window` is in front.
    fn on_foreground(&mut self, window: HWND) {
        let reason = gamemode::reason_to_yield(window, &self.config);
        let suspend = reason.is_some();
        if suspend != self.suspended {
            match &reason {
                Some(r) => log!("game mode: hotkey released ({r})"),
                None => log!("game mode: hotkey active again"),
            }
            self.suspended = suspend;
            self.sync_hotkey();
        }
    }

    fn run_hotkey(&mut self) {
        trace!("WM_HOTKEY");
        // A window can become fullscreen without a foreground change. If that
        // happened, give the swallowed key back to it and step aside.
        let fg = unsafe { GetForegroundWindow() };
        if gamemode::reason_to_yield(fg, &self.config).is_some() {
            self.on_foreground(fg);
            input::send_key_down(self.hotkey.vk);
            return;
        }
        let ctx = flip::Context {
            hwnd: self.hwnd,
            hotkey: &self.hotkey,
            config: &self.config,
            layouts: &self.layouts,
        };
        flip::run(&ctx);
        trim_memory();
    }

    fn handle_command(&mut self, cmd: Command) {
        match cmd {
            Command::TogglePause => {
                self.paused = !self.paused;
                log!("{}", if self.paused { "paused" } else { "resumed" });
                self.sync_hotkey();
            }
            Command::ToggleAutostart => {
                let enable = !autostart::is_enabled();
                if let Err(e) = autostart::set(enable) {
                    log!("autostart: {e}");
                }
            }
            Command::OpenSettings => open_settings(),
            Command::Reload => self.reload(true),
            Command::OpenLogFolder => shell_open(&config::dir().to_string_lossy()),
            Command::About | Command::Exit => {} // handled without borrowing the app
        }
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Runs `f` with the app state. Returns `None` if the state is already
/// borrowed (re-entrant message while a modal loop runs) or not set up yet.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => guard.as_mut().map(f),
        Err(_) => None,
    })
}

fn parse_hotkey(text: &str) -> Hotkey {
    Hotkey::parse(text).unwrap_or_else(|e| {
        log!("invalid hotkey ({e}); using {}", hotkey::DEFAULT_HOTKEY);
        Hotkey::parse(hotkey::DEFAULT_HOTKEY).expect("default hotkey parses")
    })
}

fn load_layouts(config: &Config) -> Layouts {
    layouts::load(config.english_layout.as_deref(), config.persian_layout.as_deref())
}

/// Gives back memory pages that were only needed during start-up or a flip,
/// so the idle working set stays small.
fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn shell_open(target: &str) {
    let file = HSTRING::from(target);
    unsafe {
        ShellExecuteW(None, w!("open"), &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Opens config.toml in the default editor for .toml files, or Notepad.
fn open_settings() {
    let path = config::path();
    if !path.exists() {
        config::load();
    }
    let mut len = 0u32;
    let has_editor = unsafe {
        AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, w!(".toml"), w!("open"), None, &mut len)
    }
    .is_ok();
    if has_editor {
        shell_open(&path.to_string_lossy());
    } else {
        let args = HSTRING::from(format!("\"{}\"", path.display()));
        unsafe {
            ShellExecuteW(None, w!("open"), w!("notepad.exe"), &args, PCWSTR::null(), SW_SHOWNORMAL);
        }
    }
}

fn show_about(hwnd: HWND, details: &str) {
    let text = HSTRING::from(format!(
        "KeyFlip {}\n\nFixes text typed with the wrong keyboard layout \
         (Persian \u{2194} English).\nSelect the text (or nothing, to fix the last word) \
         and press the hotkey.\n\n{details}\n\n{}\n\nNo keystroke logging. No network access.",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_REPOSITORY"),
    ));
    unsafe {
        MessageBoxW(Some(hwnd), &text, w!("About KeyFlip"), MB_OK | MB_ICONINFORMATION);
    }
}

fn on_tray(hwnd: HWND, event: u32) {
    if !matches!(event, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) {
        return;
    }
    // Settings are re-read whenever the menu is opened (no file watcher).
    let Some((paused, autostart)) = with_app(|app| {
        app.reload(false);
        (app.paused, autostart::is_enabled())
    }) else {
        return;
    };
    // The menu runs a modal message loop, so the app state is not borrowed here.
    match tray::show_menu(hwnd, paused, autostart) {
        Some(Command::About) => {
            let details = with_app(|app| app.layouts.summary()).unwrap_or_default();
            show_about(hwnd, &details);
        }
        Some(Command::Exit) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        Some(cmd) => {
            with_app(|app| app.handle_command(cmd));
        }
        None => {}
    }
    trim_memory();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            with_app(|app| app.run_hotkey());
            LRESULT(0)
        }
        WM_FOREGROUND_CHANGED => {
            with_app(|app| app.on_foreground(HWND(lparam.0 as *mut _)));
            LRESULT(0)
        }
        WM_TRAY => {
            on_tray(hwnd, (lparam.0 & 0xFFFF) as u32);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Light/dark taskbar switch: reload the matching icons.
            with_app(|app| {
                app.tray.load_icons();
                app.update_tray();
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            APP.with(|cell| {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    *app = None; // removes the tray icon
                }
            });
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.with(|c| c.get()) => {
            // Explorer restarted: the tray icon has to be added again.
            with_app(|app| {
                let tooltip = app.tooltip();
                app.tray.show(&tooltip, app.paused);
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn create_window() -> windows::core::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("KeyFlipWindow"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A real (never shown) top-level window rather than a message-only
        // one, so it receives TaskbarCreated and WM_SETTINGCHANGE broadcasts.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("KeyFlipWindow"),
            w!("KeyFlip"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

/// Returns false if another KeyFlip is already running in this session.
fn acquire_single_instance() -> bool {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\KeyFlip.SingleInstance")) {
            // The handle is intentionally leaked: it must live as long as the process.
            Ok(_handle) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

fn main() {
    if !acquire_single_instance() {
        return; // a second launch exits silently
    }
    let dir = config::dir();
    let _ = std::fs::create_dir_all(&dir);
    log::init(dir.join("keyflip.log"));
    log!("KeyFlip {} starting", env!("CARGO_PKG_VERSION"));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let loaded = config::load();
    // The installer passes this: it has its own "Start with Windows" checkbox.
    let keep_autostart = std::env::args().any(|a| a == "--no-autostart");
    if (loaded.created && !keep_autostart) || autostart::is_stale() {
        // First run (or the exe was moved): start with Windows by default.
        match autostart::set(true) {
            Ok(()) => log!("autostart enabled"),
            Err(e) => log!("autostart: {e}"),
        }
    }

    let hwnd = match create_window() {
        Ok(h) => h,
        Err(e) => {
            log!("cannot create the window: {e}");
            return;
        }
    };
    TASKBAR_CREATED.with(|c| c.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }));

    let config = loaded.config;
    let mut app = App {
        hwnd,
        hotkey: parse_hotkey(&config.hotkey),
        layouts: load_layouts(&config),
        config,
        tray: Tray::new(hwnd),
        registered: false,
        paused: false,
        suspended: false,
        _hook: ForegroundHook::install(hwnd),
        warned: false,
    };
    if app._hook.is_none() {
        log!("cannot install the foreground hook; game mode is off");
    }
    app.suspended = gamemode::reason_to_yield(unsafe { GetForegroundWindow() }, &app.config).is_some();
    let tooltip = app.tooltip();
    app.tray.show(&tooltip, false);
    app.sync_hotkey();
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    trim_memory();

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    log!("KeyFlip exiting");
}
