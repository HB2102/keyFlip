<div align="center">

<img src="assets/keyflip.png" width="96" alt="KeyFlip icon">

# KeyFlip

**Typed in the wrong keyboard layout? Fix it with one hotkey.**<br>
Persian ⇄ English, for Windows and Linux

[![Latest release](https://img.shields.io/github/v/release/HB2102/keyFlip?color=2563eb)](https://github.com/HB2102/keyFlip/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/HB2102/keyFlip/total?color=2563eb)](https://github.com/HB2102/keyFlip/releases)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-2563eb)
![Linux: .deb and .tar.gz](https://img.shields.io/badge/Linux-.deb%20%7C%20.tar.gz-2563eb)
[![MIT license](https://img.shields.io/badge/license-MIT-2563eb)](LICENSE)

### ⬇ Download for [Windows](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe) · [Ubuntu / Mint / Debian](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) · [other Linux](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz)

[Install](#install) · [Usage](#usage) · [Settings](#settings) · [FAQ](#faq) · [Build](#build-from-source) · [**راهنمای فارسی**](README.fa.md)

<img src="docs/demo.svg" width="720" alt="The selected text “sghl o,fd” becomes “سلام خوبی” after pressing Win+Alt+Space">

</div>

You meant `سلام خوبی`, but the layout was still on English and you got `sghl o,fd`.
Or you meant `hello` and got `اثممخ`. Don't retype it: press **Win+Alt+Space**. KeyFlip replaces
the text with what you meant *and* switches the keyboard layout, so you can keep typing.

## Features

- **One hotkey, both directions.** KeyFlip works out which way to convert.
- **No selection needed.** With nothing selected, it fixes the last word you typed.
- **Invisible.** Just a tray icon. No windows, no administrator rights.
- **Light.** One small program (0.5 MB on Windows, 2 MB on Linux) that uses 0% CPU and about 2 MB of
  memory when idle.
- **Private.** No keyboard hook, no keystroke logging, no network access.
- **Game friendly.** The hotkey is released while a fullscreen app is in front.
- **Clipboard safe.** Whatever you had copied is restored, images included.
- **Matches your keyboard.** It reads the layouts installed on your PC, including the older Windows
  *Persian* layout.

## Install

| Your system | Download | How to install |
|---|---|---|
| **Windows** 10 / 11 | [KeyFlip-Setup.exe](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe) | Open it and follow the steps |
| **Windows**, portable | [keyflip.exe](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip.exe) | Nothing to install, just run it |
| **Ubuntu, Mint, Debian** | [keyflip_amd64.deb](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) | `sudo apt install ./keyflip_amd64.deb` |
| **Other Linux** | [keyflip-linux-x86_64.tar.gz](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz) | Unpack, run `./keyflip/install.sh` |

Not sure which Linux file you need? [See the list below](#linux). Older versions are on the
[releases page](https://github.com/HB2102/keyFlip/releases).

### Windows

Requires 64-bit Windows 10 (1809 or later) or Windows 11.

1. Download [**KeyFlip-Setup.exe**](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe).
2. Open it and follow the steps. Keep *Start KeyFlip with Windows* ticked if you want it always on.
3. Look for the KeyFlip icon next to the clock. It may be behind the **^** arrow.

> [!NOTE]
> Windows may show a blue *"Windows protected your PC"* screen, because KeyFlip is not
> code-signed. Choose **More info → Run anyway**. You can check the download against
> `SHA256SUMS.txt` on the [release page](https://github.com/HB2102/keyFlip/releases/latest),
> or [build it yourself](#build-from-source).

<details>
<summary><b>Install from PowerShell</b></summary>

```powershell
Invoke-WebRequest https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe -OutFile "$env:TEMP\KeyFlip-Setup.exe"
& "$env:TEMP\KeyFlip-Setup.exe"
```

Add `/VERYSILENT` to the second line to install without any questions.

</details>

<details>
<summary><b>Portable version</b></summary>

Download [**keyflip.exe**](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip.exe),
put it in a permanent folder and run it. On its first run it turns on *Start with Windows*;
you can switch that off in the tray menu. To remove it, untick *Start with Windows*, choose *Exit*,
then delete `keyflip.exe` and the folder `%APPDATA%\KeyFlip`.

</details>

- **Update:** run the new installer. It closes KeyFlip, replaces it and keeps your settings.
- **Uninstall:** *Windows Settings → Apps → KeyFlip → Uninstall*.

### Linux

Requires a 64-bit PC, with both an English and a Persian layout added in your keyboard settings.

| Your Linux | Package | Supported |
|---|---|---|
| **Ubuntu**, **Debian** with GNOME | [`.deb`](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) | Yes |
| **Linux Mint**, Xubuntu, Ubuntu MATE | [`.deb`](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) | Yes |
| **Fedora Workstation**, **Arch**, **openSUSE** and others with GNOME, Xfce, Cinnamon or MATE | [`.tar.gz`](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz) | Yes |
| **KDE Plasma** on any distribution (Kubuntu, Fedora KDE, …) | [`.deb`](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) or [`.tar.gz`](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz) | Only in an X11 session |
| Sway, Hyprland and other Wayland-only desktops | – | Not yet |

GNOME works with both X11 and Wayland; Wayland has [some differences](#gnome-on-wayland). To see which
one you are using, run `echo $XDG_SESSION_TYPE`.

**`.deb` (Ubuntu, Linux Mint, Debian):**

```bash
wget https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb
sudo apt install ./keyflip_amd64.deb
```

Then start **KeyFlip** from the applications menu.

**`.tar.gz` (any other distribution):** installs into your home folder and asks for `sudo` only on
Wayland.

```bash
wget https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz
tar xzf keyflip-linux-x86_64.tar.gz
./keyflip/install.sh
```

On its first run KeyFlip turns on automatic start; you can switch that off in the tray menu. GNOME
shows tray icons only with the
[AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/), which
Ubuntu includes. Without a tray, use these commands:

| Command | What it does |
|---|---|
| `keyflip --pause` | Pause, or resume |
| `keyflip --reload` | Re-read the settings and keyboard layouts |
| `keyflip --quit` | Exit |

- **Update:** install the new version the same way. After updating the `.deb`, restart KeyFlip.
- **Uninstall:** `sudo apt remove keyflip`, or `./keyflip/install.sh --uninstall`.

#### GNOME on Wayland

Wayland does not let apps listen for a hotkey or press keys, so KeyFlip works differently there:

- **Pressing keys.** It creates a virtual keyboard through `/dev/uinput`. The package adds a udev rule
  that allows this for the user logged in at the screen.
- **Hotkey.** It adds its hotkey to *Settings → Keyboard → Custom Shortcuts* while it runs, with a
  second, internal entry that tells it when you have released the keys.
- **Layout.** It switches the layout with GNOME's own shortcut (normally Super+Space).

> [!WARNING]
> The udev rule lets *every* program you run press keys, not only KeyFlip. That is how X11 has always
> worked, but Wayland is stricter by default. KeyFlip's virtual keyboard can't read what you type.

Two things don't work there: KeyFlip can't see native Wayland windows, so it does not step aside for
fullscreen or excluded apps unless they run through XWayland (as most games do), and it can't recognise
terminals, so don't use the hotkey in one.

## Usage

| Situation | What to do | Result |
|---|---|---|
| A sentence is in the wrong layout | Select it, press **Win+Alt+Space** | The selection is converted |
| You just typed a wrong word | Press **Win+Alt+Space** | The word before the cursor is converted |

Mostly Latin letters are converted to Persian, and mostly Persian letters to English. Spaces, line
breaks and emoji stay as they are. Persian digits become English digits when converting to English.

Click the tray icon for the menu:

| Item | What it does |
|---|---|
| **Pause / Resume** | Releases the hotkey until you resume |
| **Start with Windows** / **the desktop** | Turns automatic start on or off |
| **Open settings** | Opens `config.toml` in your editor |
| **Reload settings & layouts** | Use it after installing another keyboard layout |
| **Open log folder** | Errors and events only, never your text |
| **About** / **Exit** | Version and detected layouts / quit |

## Settings

Choose *Open settings* in the tray menu, edit, save, and open the tray menu once more to apply.
The file is `%APPDATA%\KeyFlip\config.toml` on Windows and `~/.config/keyflip/config.toml` on Linux.

| Setting | Default | Meaning |
|---|---|---|
| `hotkey` | `"Win+Alt+Space"` | `Ctrl`, `Alt`, `Shift`, `Win` plus a key: `A`–`Z`, `0`–`9`, `F1`–`F24`, `Space`, `Pause`, … |
| `no_selection` | `"last_word"` | With nothing selected: `"last_word"` or `"nothing"` |
| `switch_layout` | `true` | Switch the keyboard layout after converting |
| `disable_in_fullscreen` | `true` | Release the hotkey while a fullscreen app is in front |
| `excluded_apps` | `[]` | Programs that always keep the hotkey, e.g. `["cs2.exe"]` |
| `english_layout`, `persian_layout` | automatic | Windows only: pick a layout by its ID if you have several, e.g. `"00050429"` |

A mistake in this file never stops KeyFlip: it uses the defaults and writes the error to the log.

## FAQ

<details>
<summary><b>Nothing happens when I press the hotkey</b></summary>

- Is the tray icon there, and not dimmed (paused)?
- Does another program use the same hotkey? KeyFlip shows one notification when that happens.
  Choose another `hotkey` in the settings.
- On Linux: is it a terminal window, or a Wayland session other than GNOME? Neither is supported.
- Is the window running as administrator? Windows does not let normal programs send keys to it.
  KeyFlip never asks for administrator rights, so it cannot work there.
- Is a fullscreen app in front? See `disable_in_fullscreen`.
- Still stuck? *Open log folder* shows what happened. You can also
  [open an issue](https://github.com/HB2102/keyFlip/issues).

</details>

<details>
<summary><b>Is it a keylogger?</b></summary>

No. KeyFlip installs no keyboard hook and does not record what you type. The system wakes it only
when you press its hotkey, and it then reads only the text it is about to convert. It makes no network
connections, and your text is never written to the log.

</details>

<details>
<summary><b>Do I have to close it before playing a game?</b></summary>

No. The hotkey is released while a fullscreen app is in front and comes back afterwards. For games
in a window, add the program to `excluded_apps`.

</details>

<details>
<summary><b>Why is the wrong text in my clipboard history?</b></summary>

KeyFlip reads the selection by pressing Ctrl+C for you, so the app you are in may add the original
text to the history. The converted text is marked as private: Windows (Win+V) and KDE keep it out, but
some Linux clipboard managers ignore that mark.

</details>

<details>
<summary><b>Why doesn't it work in Linux terminals?</b></summary>

There, Ctrl+C stops the running program instead of copying, so KeyFlip leaves terminal windows alone.
It can't recognise a terminal *inside* another program, such as the one in VS Code: don't use the
hotkey there.

</details>

<details>
<summary><b>The last word isn't converted in some apps</b></summary>

To find the last word, KeyFlip selects back to the start of the line with Shift+Home. Some programs,
such as terminals, don't support that. Select the text yourself there.

</details>

## Roadmap

- [ ] Wayland support for KDE and other desktops.
- [ ] More language pairs. The conversion code already works from a table built out of two
      installed layouts, but Persian and English are currently fixed.
- [ ] Smarter direction detection using a dictionary.

Ideas and bug reports are welcome in the [issues](https://github.com/HB2102/keyFlip/issues).
Changes in each version are listed in the [changelog](CHANGELOG.md).

## Build from source

KeyFlip is written in [Rust](https://rustup.rs) and depends on `serde` and `toml`, plus `windows`
on Windows and `x11rb` and `ksni` on Linux.

**Windows:** install Rust and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
(*Desktop development with C++*), then:

```powershell
git clone https://github.com/HB2102/keyFlip.git
cd keyFlip
cargo test
cargo build --release     # target\release\keyflip.exe
```

To build the installer as well, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run:

```powershell
powershell -ExecutionPolicy Bypass -File tools\package.ps1     # everything goes to dist\
```

**Linux:** this builds a static program that runs on any distribution.

```bash
git clone https://github.com/HB2102/keyFlip.git
cd keyFlip
rustup target add x86_64-unknown-linux-musl
cargo test --target x86_64-unknown-linux-musl
sh tools/package.sh     # .deb and .tar.gz go to dist/ (needs dpkg-deb)
```

<details>
<summary><b>Building without Visual Studio (GNU toolchain)</b></summary>

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
rustup component add llvm-tools
# The windows crate needs a dlltool; llvm-ar acts as one when it has that name
Copy-Item "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin\llvm-ar.exe" "$env:USERPROFILE\.cargo\bin\dlltool.exe"
cargo build --release
```

</details>

<details>
<summary><b>How it works</b></summary>

1. The system reports the hotkey (`RegisterHotKey` on Windows, `XGrabKey` on X11, a custom shortcut
   on GNOME Wayland). Until then the process sleeps.
2. KeyFlip saves the clipboard and waits for you to release the keys.
3. It sends Ctrl+C. If nothing was selected, it selects the last word and copies that.
4. It converts the text with a table built from your installed layouts (`ToUnicodeEx`, XKB).
5. It pastes the result with Ctrl+V and asks the window to switch its layout.
6. It restores the clipboard.

| File | Contents |
|---|---|
| `src/convert.rs` | Conversion and direction detection |
| `src/flip.rs` | The steps above, independent of the system |
| `src/config.rs`, `src/hotkey.rs`, `src/log.rs` | Settings, hotkey names, log |
| `src/win/` | Windows: message loop, clipboard, keys, layouts, tray |
| `src/linux/` | Linux: the same for X11; `gnome.rs` and `uinput.rs` are for Wayland |
| `installer/` | Inno Setup script, Linux install script |

</details>

<details>
<summary><b>Publishing a new version</b></summary>

1. Change `version` in `Cargo.toml` and run `cargo build`, which updates `Cargo.lock`.
2. Add a section for the version to `CHANGELOG.md`.
3. Commit, then push a matching tag:

   ```powershell
   git tag v0.3.0
   git push origin main v0.3.0
   ```

GitHub Actions tests and builds everything for Windows and Linux, and publishes the release.

</details>

## License

[MIT](LICENSE)
