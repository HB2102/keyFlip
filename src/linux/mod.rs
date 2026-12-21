//! The Linux app: a process without windows, blocked on the X11 connection. It
//! only wakes up for the global hotkey, tray commands, focus changes and
//! clipboard requests; there are no timers while idle.
//!
//! On GNOME's Wayland sessions it is connected to XWayland, and `gnome` takes
//! care of what Wayland doesn't let X11 apps do.

mod autostart;
mod clipboard;
mod desktop;
mod gamemode;
mod gnome;
mod keyboard;
mod tray;
mod uinput;
mod x11;

use std::ffi::OsString;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::rc::Rc;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use crate::config::{self, Config};
use crate::hotkey::Hotkey;
use crate::log;
use clipboard::Clipboard;
use desktop::{Input, X11Input};
use gnome::Gnome;
use keyboard::Keyboard;
use tray::Tray;
use x11::{Error, X};

const USAGE: &str = "\
Usage: keyflip [OPTION]

Without an option, KeyFlip starts in the background. These options control the
KeyFlip that is already running:

  --flip        do what the hotkey does
  --pause       pause, or resume if it is paused
  --reload      re-read the settings and keyboard layouts
  --quit        exit

  --version     show the version
  --help        show this help";

/// Sent to the main loop by the tray and by `keyflip --pause` etc.
#[derive(Clone, Copy)]
enum Command {
    TogglePause,
    ToggleAutostart,
    OpenSettings,
    ReloadSettings,
    ReloadAll,
    OpenLogFolder,
    About,
    Exit,
    Flip,
    /// All keys are up again; see `Gnome::wait_for_release`.
    Released,
}

impl Command {
    fn from_number(number: u32) -> Option<Command> {
        use Command::*;
        [
            TogglePause,
            ToggleAutostart,
            OpenSettings,
            ReloadSettings,
            ReloadAll,
            OpenLogFolder,
            About,
            Exit,
            Flip,
            Released,
        ]
        .into_iter()
        .find(|&command| command as u32 == number)
    }
}

struct App {
    x: Rc<X>,
    config: Config,
    hotkey: Hotkey,
    keyboard: Keyboard,
    clipboard: Clipboard,
    tray: Tray,
    /// Set in a Wayland session.
    gnome: Option<Gnome>,
    /// The layout that was active last, not counting others than Persian (X11).
    persian: Option<u8>,
    /// The focused window, whose fullscreen state we watch.
    active: Window,
    /// We currently receive the hotkey.
    registered: bool,
    /// Paused by the user.
    paused: bool,
    /// Released because a fullscreen or excluded app is in front (game mode).
    suspended: bool,
    /// The "hotkey in use" notification has been shown.
    warned: bool,
    /// The keyboard layouts have changed and must be read again.
    layouts_changed: bool,
}

impl App {
    /// Grabs or releases the hotkey to match the current state.
    fn sync_hotkey(&mut self) {
        let want = !self.paused && !self.suspended;
        if want && !self.registered {
            self.registered = match &self.gnome {
                Some(gnome) => gnome.add_shortcuts(&self.hotkey),
                None => self.keyboard.grab(&self.x, &self.hotkey),
            };
            if !self.registered && !self.warned {
                self.warned = true;
                let hotkey = self.hotkey.display();
                let problem = match self.gnome {
                    Some(_) => "could not be added to GNOME's shortcuts",
                    None => "is already used by another app",
                };
                log!("hotkey {hotkey} {problem}");
                let settings = config::path();
                notify(
                    "KeyFlip: hotkey unavailable",
                    &format!("{hotkey} {problem}. Choose another hotkey in {}", settings.display()),
                );
            }
        } else if !want {
            self.release_hotkey();
        }
        self.tray.update(tooltip(&self.hotkey, self.paused, self.suspended), self.paused);
    }

    fn release_hotkey(&mut self) {
        if self.registered {
            match &self.gnome {
                Some(gnome) => gnome.remove_shortcuts(),
                None => self.keyboard.ungrab(&self.x),
            }
            self.registered = false;
        }
    }

    fn reload_settings(&mut self) {
        self.config = config::load().config;
        let hotkey = Hotkey::parse_or_default(&self.config.hotkey);
        if hotkey != self.hotkey {
            log!("hotkey changed to {}", hotkey.display());
            self.release_hotkey();
            self.hotkey = hotkey;
            self.warned = false;
        }
        self.check_game_mode();
        self.sync_hotkey();
    }

    fn reload_layouts(&mut self) {
        self.layouts_changed = false;
        match Keyboard::load(&self.x) {
            Ok(keyboard) => {
                if keyboard.summary() != self.keyboard.summary() {
                    log!("layouts changed: {}", keyboard.summary());
                }
                // Key codes may have moved, so the hotkey is grabbed again.
                let grab_again = self.gnome.is_none();
                if grab_again {
                    self.release_hotkey();
                }
                self.keyboard = keyboard;
                if grab_again {
                    self.sync_hotkey();
                }
            }
            Err(e) => log!("cannot read the keyboard layouts: {e}"),
        }
    }

    fn on_focus_change(&mut self) {
        let window = gamemode::active_window(&self.x);
        if window != self.active {
            if self.active != NONE {
                self.x.watch_properties(self.active, false);
            }
            if window != NONE {
                self.x.watch_properties(window, true);
            }
            self.active = window;
        }
        self.check_game_mode();
    }

    fn check_game_mode(&mut self) {
        let reason = gamemode::reason_to_yield(&self.x, self.active, &self.config);
        if reason.is_some() != self.suspended {
            match &reason {
                Some(r) => log!("game mode: hotkey released ({r})"),
                None => log!("game mode: hotkey active again"),
            }
            self.suspended = reason.is_some();
            self.sync_hotkey();
        }
    }

    fn run_hotkey(&mut self) {
        // The key press has given us the keyboard; hand it back to the app.
        let _ = self.x.conn.ungrab_keyboard(CURRENT_TIME);
        let _ = self.x.conn.flush();
        if gamemode::is_terminal(&self.x, gamemode::active_window(&self.x)) {
            log!("hotkey ignored: Ctrl+C would stop the program running in this terminal");
            return;
        }
        let mut x11_input;
        let input: &mut dyn Input = match &mut self.gnome {
            Some(gnome) => gnome,
            None => {
                x11_input = X11Input::new(&self.x, &self.keyboard, &self.hotkey, self.persian);
                &mut x11_input
            }
        };
        desktop::run(input, &mut self.clipboard, &self.keyboard, &self.config);
    }

    /// Returns false when KeyFlip should exit.
    fn handle_command(&mut self, command: Command) -> bool {
        match command {
            Command::TogglePause => {
                self.paused = !self.paused;
                log!("{}", if self.paused { "paused" } else { "resumed" });
                self.sync_hotkey();
            }
            Command::ToggleAutostart => {
                if let Err(e) = autostart::set(!autostart::is_enabled()) {
                    log!("autostart: {e}");
                }
                self.sync_hotkey(); // refreshes the menu
            }
            Command::OpenSettings => {
                if !config::path().exists() {
                    config::load();
                }
                open(&config::path());
            }
            Command::ReloadSettings => self.reload_settings(),
            Command::ReloadAll => {
                self.reload_settings();
                self.reload_layouts();
            }
            Command::OpenLogFolder => open(&log::dir()),
            Command::About => notify(
                &format!("KeyFlip {}", env!("CARGO_PKG_VERSION")),
                &format!(
                    "Fixes text typed with the wrong keyboard layout (Persian \u{2194} English).\n{}\n{}",
                    self.keyboard.summary(),
                    env!("CARGO_PKG_REPOSITORY")
                ),
            ),
            Command::Exit => return false,
            Command::Flip if !self.paused && !self.suspended => self.run_hotkey(),
            Command::Flip | Command::Released => {}
        }
        true
    }

    /// Returns false when KeyFlip should exit.
    fn handle_event(&mut self, event: Event) -> bool {
        if self.clipboard.handle(&event) {
            return true;
        }
        let atoms = self.x.atoms;
        match event {
            Event::KeyPress(_) if self.registered => self.run_hotkey(),
            Event::PropertyNotify(e) if e.window == self.x.root && e.atom == atoms._NET_ACTIVE_WINDOW => {
                self.on_focus_change();
            }
            Event::PropertyNotify(e) if e.window == self.active && e.atom == atoms._NET_WM_STATE => {
                self.check_game_mode();
            }
            Event::XkbNewKeyboardNotify(_) | Event::XkbMapNotify(_) => self.layouts_changed = true,
            Event::XkbStateNotify(e) => {
                let group = e.locked_group.into();
                if self.keyboard.is_persian(group) {
                    self.persian = Some(group);
                }
            }
            Event::ClientMessage(e) if e.type_ == atoms.KEYFLIP_COMMAND => {
                if let Some(command) = Command::from_number(e.data.as_data32()[0]) {
                    return self.handle_command(command);
                }
            }
            _ => {}
        }
        true
    }

    /// Runs until KeyFlip should exit, or fails when the session ends.
    fn run(&mut self) -> Result<(), Error> {
        loop {
            let event = match self.clipboard.poll_event() {
                Some(event) => event,
                // A layout change is reported by a burst of events: wait for the last.
                None if self.layouts_changed => {
                    self.reload_layouts();
                    continue;
                }
                None => self.x.conn.wait_for_event()?,
            };
            if !self.handle_event(event) {
                return Ok(());
            }
        }
    }
}

fn tooltip(hotkey: &Hotkey, paused: bool, suspended: bool) -> String {
    if paused {
        "KeyFlip \u{2014} Paused".into()
    } else if suspended {
        format!("KeyFlip \u{2014} {} (off while a fullscreen app is in front)", hotkey.display())
    } else {
        format!("KeyFlip \u{2014} {}", hotkey.display())
    }
}

/// Runs a desktop helper program without waiting for it.
fn run_helper(program: &'static str, args: Vec<OsString>) {
    std::thread::spawn(move || {
        let status = std::process::Command::new(program)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            Ok(status) if status.success() => {}
            Ok(status) => log!("{program} failed ({status})"),
            Err(e) => log!("cannot run {program}: {e}"),
        }
    });
}

fn open(path: &Path) {
    run_helper("xdg-open", vec![path.into()]);
}

fn notify(title: &str, text: &str) {
    run_helper(
        "notify-send",
        vec!["--app-name=KeyFlip".into(), "--icon=keyflip".into(), title.into(), text.into()],
    );
}

fn is_wayland() -> bool {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("wayland") => true,
        Ok("x11") => false,
        _ => std::env::var_os("WAYLAND_DISPLAY").is_some(),
    }
}

/// Connects to what a Wayland session needs. `None` on X11.
fn wayland_support() -> Result<Option<Gnome>, Error> {
    if !is_wayland() {
        return Ok(None);
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.split(':').any(|name| name.eq_ignore_ascii_case("GNOME")) {
        return Err("On Wayland, KeyFlip supports only GNOME so far. \
                    Log out and choose an X11 (Xorg) session on the login screen."
            .into());
    }
    Ok(Some(Gnome::new()?))
}

/// `keyflip --pause` and friends: passes a command to the running KeyFlip.
fn control(command: Command) -> Result<(), Error> {
    let x = X::connect()?;
    let window = x.running_instance();
    if window == NONE {
        return Err("KeyFlip is not running".into());
    }
    x11::post_command(&x.conn, window, x.atoms.KEYFLIP_COMMAND, command as u32);
    x.conn.sync()?; // make sure it has arrived before we disconnect
    Ok(())
}

fn start(autostarted: bool) -> Result<(), Error> {
    let x = Rc::new(X::connect()?);
    if !x.acquire_single_instance()? {
        println!("KeyFlip is already running.");
        return Ok(());
    }
    let gnome = wayland_support().inspect_err(|e| {
        if !autostarted {
            let _ = std::process::Command::new("notify-send").args(["KeyFlip", &e.to_string()]).status();
        }
    })?;
    let session = if gnome.is_some() { "GNOME on Wayland" } else { "X11" };
    log!("KeyFlip {} starting ({session})", env!("CARGO_PKG_VERSION"));
    x.listen()?;

    let loaded = config::load();
    if loaded.created || autostart::is_stale() {
        // First run (or the program was moved): start with the desktop by default.
        match autostart::set(true) {
            Ok(()) => log!("autostart enabled"),
            Err(e) => log!("autostart: {e}"),
        }
    }
    let hotkey = Hotkey::parse_or_default(&loaded.config.hotkey);
    let keyboard = Keyboard::load(&x)?;
    log!("layouts: {}", keyboard.summary());
    let persian = keyboard::active_group(&x);
    let mut app = App {
        tray: Tray::new(&x, tooltip(&hotkey, false, false)),
        clipboard: Clipboard::new(x.clone()),
        config: loaded.config,
        hotkey,
        keyboard,
        gnome,
        persian,
        active: NONE,
        registered: false,
        paused: false,
        suspended: false,
        warned: false,
        layouts_changed: false,
        x,
    };
    app.on_focus_change();
    app.sync_hotkey();
    let result = app.run();
    if result.is_ok() {
        app.release_hotkey();
        app.clipboard.hand_over();
        app.tray.remove();
    }
    log!("KeyFlip exiting");
    result
}

pub fn main() -> ExitCode {
    let mut autostarted = false;
    let mut command = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--autostart" => autostarted = true,
            "--flip" => command = Some(Command::Flip),
            "--released" => command = Some(Command::Released),
            "--pause" => command = Some(Command::TogglePause),
            "--reload" => command = Some(Command::ReloadAll),
            "--quit" => command = Some(Command::Exit),
            "--version" => {
                println!("KeyFlip {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => {
                eprintln!("Unknown option {arg}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }
    let result = match command {
        Some(command) => control(command),
        None => {
            log::init();
            start(autostarted).inspect_err(|e| log!("{e}"))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("keyflip: {e}");
            ExitCode::FAILURE
        }
    }
}
