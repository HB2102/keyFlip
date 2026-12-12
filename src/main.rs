#![windows_subsystem = "windows"]

mod clipboard;
mod config;
mod convert;
mod flip;
mod hotkey;
mod input;
mod layouts;
mod log;

use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, MSG, WINDOW_EX_STYLE, WM_DESTROY, WM_HOTKEY, WNDCLASSW,
    WS_OVERLAPPED,
};

use config::Config;
use hotkey::Hotkey;
use layouts::Layouts;

struct App {
    hwnd: HWND,
    config: Config,
    hotkey: Hotkey,
    layouts: Layouts,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => guard.as_mut().map(f),
        Err(_) => None, // re-entered while busy; ignore
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            with_app(|app| {
                let ctx = flip::Context {
                    hwnd: app.hwnd,
                    hotkey: &app.hotkey,
                    config: &app.config,
                    layouts: &app.layouts,
                };
                flip::run(&ctx);
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = std::path::PathBuf::from(appdata).join("KeyFlip");
        let _ = std::fs::create_dir_all(&dir);
        log::init(dir.join("keyflip.log"));
    }
    log!("KeyFlip {} starting", env!("CARGO_PKG_VERSION"));

    let config = Config::default();
    let hotkey = Hotkey::parse(&config.hotkey).unwrap_or_else(|e| {
        log!("invalid hotkey: {e}; using {}", hotkey::DEFAULT_HOTKEY);
        Hotkey::parse(hotkey::DEFAULT_HOTKEY).expect("default hotkey parses")
    });

    let hwnd = unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("KeyFlipWindow"),
            ..Default::default()
        };
        RegisterClassW(&class);
        match CreateWindowExW(
            WINDOW_EX_STYLE(0),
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
        ) {
            Ok(h) => h,
            Err(e) => {
                log!("CreateWindowExW failed: {e}");
                return;
            }
        }
    };

    let layouts = layouts::load(config.english_layout.as_deref(), config.persian_layout.as_deref());
    if !hotkey::register(hwnd, &hotkey) {
        log!("hotkey {} is already in use by another app", hotkey.display());
    }
    APP.with(|cell| {
        *cell.borrow_mut() = Some(App { hwnd, config, hotkey, layouts });
    });

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    log!("KeyFlip exiting");
}
