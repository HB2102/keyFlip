# Changelog

Versions follow [Semantic Versioning](https://semver.org).

## [0.3.0] - Unreleased

- **GNOME on Wayland** (the default on Ubuntu and Fedora). The hotkey becomes a GNOME custom shortcut,
  and keys are pressed with a virtual keyboard. For that the packages now add a udev rule that gives
  the logged-in user access to `/dev/uinput`.
- `keyflip --flip` does what the hotkey does, for binding it to a key yourself.

## [0.2.0] - 2026-12-19

- **Linux version** for X11 sessions, with the same features: hotkey, last word, layout switching,
  clipboard restore, tray menu, game mode and autostart. Wayland is not supported yet.
- Linux packages: `.deb`, and `.tar.gz` with an install script.
- `keyflip --pause`, `--reload` and `--quit` control the running KeyFlip on Linux.
- No changes to how the Windows version works.

## [0.1.0] - 2026-12-19

First public release.

- Convert the selected text between Persian and English with one hotkey (Win+Alt+Space).
- With nothing selected, convert the last word before the cursor.
- Switch the window's keyboard layout to the right language after converting.
- Character table built from the Persian and English layouts installed on your PC, for both
  *Persian (Standard)* and the legacy *Persian* layout.
- Clipboard restored afterwards; converted text stays out of clipboard history.
- Hotkey released automatically while a fullscreen app or an excluded program is in front.
- Tray menu, `config.toml` settings, start with Windows.
- Installer and portable exe.
