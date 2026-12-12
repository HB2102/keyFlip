# KeyFlip

**Fix text typed with the wrong keyboard layout — Persian ⇄ English — with one hotkey.**

You type `sghl o,fd` because the layout was still on English, when you meant `سلام خوبی`.
Or you type `اثممخ` when you meant `hello`. Select the text (or don't select anything) and
press **Ctrl+Alt+Space**: KeyFlip replaces it with what you meant and switches the window's
keyboard layout to the right language so you can keep typing.

![KeyFlip demo](docs/demo.gif) <!-- TODO: record a demo GIF -->

- Tiny native Windows app: a single portable `.exe` (~500 KB), no installer, no runtime.
- Invisible: only a tray icon. Starts with Windows, no admin rights, no popups.
- **0% CPU and ~1–2 MB RAM when idle**: it sits blocked in the Win32 message loop and only
  wakes up for its hotkey.
- **Not a keylogger**: it never hooks or records the keyboard. It only reacts to its own
  registered hotkey.
- Gets out of the way of games: the hotkey is released while a fullscreen app is in front.
- Your clipboard is restored after every conversion, and the converted text is kept out of
  clipboard history (Win+V).

## Download and run

1. Download `keyflip.exe` from the [Releases](../../releases) page.
2. Put it anywhere (for example `%LOCALAPPDATA%\Programs\KeyFlip\`) and run it.

That's it. A small icon appears in the notification area and KeyFlip is added to
*Start with Windows* (you can turn that off in the tray menu). Running it a second time does
nothing — only one instance runs at a time.

> Windows SmartScreen may warn about an unknown publisher the first time, because the exe
> isn't code-signed. Choose *More info → Run anyway*, or build it yourself (see below).

## Usage

| You have… | Do this | Result |
|---|---|---|
| Selected text typed in the wrong layout | Press **Ctrl+Alt+Space** | The selection is converted and the layout switches |
| Just typed a wrong word (nothing selected) | Press **Ctrl+Alt+Space** | The word before the cursor is converted |

The direction is detected automatically: mostly Latin letters → converted to Persian, mostly
Persian letters → converted to English. Spaces, line breaks, digits, emoji and anything else
that isn't on the keyboard pass through unchanged.

KeyFlip reads your **installed** Persian layout (Persian *Standard*/ISIRI 9147 or the legacy
*Persian* layout) to build its character table, so it matches exactly what your keyboard
produces. If no Persian layout is installed it falls back to built-in tables.

### Tray menu

Right-click (or left-click) the tray icon:

- **Pause / Resume** — releases the hotkey until you resume.
- **Start with Windows** — adds/removes KeyFlip in
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (no admin needed).
- **Open settings** — opens `config.toml` in your editor.
- **Reload settings & layouts** — re-reads the settings and the installed keyboard layouts.
- **Open log folder**, **About**, **Exit**.

## Settings

Settings live in `%APPDATA%\KeyFlip\config.toml`, created with comments on first run.
They are re-read every time you open the tray menu. If the file is broken, KeyFlip keeps
running with the defaults and writes the error to the log.

```toml
hotkey = "Ctrl+Alt+Space"       # modifiers: Ctrl, Alt, Shift, Win; key: A-Z, 0-9, F1-F24, Space, Pause, ...
no_selection = "last_word"      # "last_word" or "nothing"
switch_layout = true            # switch the window's layout after converting
disable_in_fullscreen = true    # don't grab the hotkey while a fullscreen app/game is in front
excluded_apps = []              # e.g. ["valorant.exe", "cs2.exe"]
# english_layout = "00000409"   # optional KLID override
# persian_layout = "00050429"   # optional KLID override ("00000429" = legacy Persian)
```

### Changing the hotkey

Edit `hotkey` in the settings, e.g. `hotkey = "Win+Shift+F"` or `hotkey = "Pause"`, then open
the tray menu (or click *Reload settings & layouts*). The tooltip of the tray icon shows the
active hotkey.

If another program already uses the combination, KeyFlip shows **one** notification asking you
to pick another hotkey — that is the only notification it ever shows. (Some launchers and
quick-entry windows use Ctrl+Alt+Space; if you see that notification, choose a different
combination.)

## Game mode

A registered hotkey costs nothing while idle, but Windows delivers that key combination to
KeyFlip instead of the active program. So KeyFlip **releases the hotkey** whenever:

- the foreground window is fullscreen on its monitor (exclusive or borderless fullscreen,
  including a browser in F11 fullscreen), or
- the foreground program is listed in `excluded_apps`.

As soon as you switch back to a normal window, the hotkey is active again. This is driven by
Windows foreground-change events — there is no polling. If a window goes fullscreen *after*
it became active, the first press of the hotkey is passed through to it and KeyFlip steps
aside. Set `disable_in_fullscreen = false` to keep the hotkey in fullscreen apps.

You never need to quit KeyFlip before playing: it installs no keyboard hook and injects
nothing into other processes, which is also why it doesn't trigger anti-cheat software.

## Limitations

- **Windows running as administrator**: Windows doesn't let a normal program send keys to an
  elevated window (UIPI). In such windows the hotkey does nothing (it is logged). KeyFlip
  deliberately never asks for admin rights.
- **Clipboard history**: KeyFlip copies the selection with Ctrl+C, so the *original* (wrong)
  text is put on the clipboard by the target app and may appear in Win+V history. The
  converted text KeyFlip pastes is marked to stay out of history and cloud sync, and your
  previous clipboard content (text, images, files…) is restored afterwards.
- **Last word**: KeyFlip selects from the cursor to the start of the line to find the last
  word. Apps where Shift+Home doesn't select text (some terminals) can only convert a selection.
- Only Persian ⇄ English for now.

## Privacy

- No keystroke logging, no keyboard hooks. KeyFlip only sees the text you ask it to convert,
  for the fraction of a second it takes to convert it.
- No network access at all.
- The log file (`%APPDATA%\KeyFlip\keyflip.log`, max 256 KB) contains errors and events only,
  never the converted text.

## Troubleshooting

- Look at the log: tray menu → *Open log folder*.
- For a step-by-step trace, start KeyFlip with the environment variable `KEYFLIP_DEBUG=1`
  (the trace contains lengths and timings, never text):

  ```powershell
  $env:KEYFLIP_DEBUG = "1"; Start-Process .\keyflip.exe
  ```

## Uninstall

Tray menu → uncheck *Start with Windows* → *Exit*. Delete `keyflip.exe` and the folder
`%APPDATA%\KeyFlip`.

## Building from source

KeyFlip is written in Rust and uses the official [`windows`](https://crates.io/crates/windows)
crate. Dependencies: `windows`, `serde`, `toml`.

### With the MSVC toolchain (recommended)

1. Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
   with the *Desktop development with C++* workload.
2. Install Rust from [rustup.rs](https://rustup.rs) (the default `x86_64-pc-windows-msvc`).
3. Build:

   ```powershell
   cargo build --release
   ```

The exe is `target\release\keyflip.exe`. Run the tests with `cargo test`.

### With the GNU toolchain (no Visual Studio)

The `windows` crate links DLL imports with `raw-dylib`, which on the GNU toolchain needs a
`dlltool` and a linker that understands LLVM import libraries. `.cargo/config.toml` already
selects `rust-lld` for the GNU target; you also need LLVM's dlltool:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
rustup component add llvm-tools
# llvm-ar acts as llvm-dlltool when it is called "dlltool"
Copy-Item "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin\llvm-ar.exe" "$env:USERPROFILE\.cargo\bin\dlltool.exe"
cargo build --release
```

### Icons

The icons in `assets/` are generated by `tools/make_icons.py` (needs Python and Pillow).
`build.rs` embeds the app icon, version information and the application manifest into the
exe by writing a `.res` file directly — no resource compiler needed.

### Releases

Pushing a tag such as `v0.1.0` runs `.github/workflows/release.yml`, which tests, builds
the release exe and attaches it to a GitHub Release.

## How it works

1. `RegisterHotKey` — Windows posts `WM_HOTKEY`; nothing runs until then.
2. Save the clipboard, wait until the hotkey's keys are released.
3. `SendInput` Ctrl+C; wait (≤300 ms) for the clipboard sequence number to change. If nothing
   was selected, select the last word (Shift+Home, copy, Shift+Right to shrink, verify).
4. Convert with the table built from the installed layouts via `ToUnicodeEx`.
5. Put the result on the clipboard (excluded from history), `SendInput` Ctrl+V, post
   `WM_INPUTLANGCHANGEREQUEST` to switch the layout.
6. Restore the original clipboard.

Source layout: `src/convert.rs` (pure conversion + tests), `flip.rs` (the hotkey operation),
`clipboard.rs`, `input.rs`, `layouts.rs`, `hotkey.rs`, `gamemode.rs`, `tray.rs`,
`autostart.rs`, `config.rs`, `log.rs`, `wait.rs`, `main.rs`.

## License

[MIT](LICENSE)

---

## راهنمای فارسی

**KeyFlip** متنی رو که با زبان اشتباه کیبورد تایپ کردی درست می‌کنه. مثلاً اگه به‌جای
«سلام خوبی» نوشتی `sghl o,fd`، متن رو انتخاب کن (یا هیچی انتخاب نکن تا فقط کلمه‌ی آخر درست
بشه) و **Ctrl+Alt+Space** رو بزن. متن درست می‌شه و زبان کیبورد همون پنجره هم عوض می‌شه.

- فقط یه فایل `exe` کوچیک، بدون نصب. با ویندوز خودش اجرا می‌شه و فقط یه آیکون کنار ساعت داره.
- موقع بیکاری تقریباً هیچ CPU و رمی مصرف نمی‌کنه.
- کی‌لاگر نیست: هیچ کلیدی رو ضبط نمی‌کنه و به اینترنت هم وصل نمی‌شه.
- وقتی بازی یا برنامه‌ی تمام‌صفحه جلوئه، کلید میانبر رو آزاد می‌کنه که به بازی برسه.
- محتوای کلیپ‌بوردت بعد از تبدیل برمی‌گرده.

تنظیمات (مثل عوض کردن کلید میانبر) توی فایل `%APPDATA%\KeyFlip\config.toml` هست؛ از منوی
آیکون گزینه‌ی *Open settings* رو بزن. توی پنجره‌هایی که با دسترسی Administrator اجرا شدن
کار نمی‌کنه (محدودیت امنیتی ویندوز).
