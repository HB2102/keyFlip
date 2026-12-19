//! KeyFlip: fixes text typed with the wrong keyboard layout (Persian <-> English).
//!
//! `convert`, `flip`, `hotkey` and `config` are shared. `win` and `linux` contain
//! everything that talks to the operating system.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod convert;
mod flip;
mod hotkey;
mod log;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
use win as platform;

fn main() -> std::process::ExitCode {
    platform::main()
}
