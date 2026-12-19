#!/bin/sh
# Installs KeyFlip for the current user. Asks for sudo only in a Wayland session,
# where KeyFlip needs permission to press keys.
#   ./install.sh               install or update, then start KeyFlip
#   ./install.sh --uninstall   remove it (your settings are kept)
set -eu

bin=$HOME/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
app=$bin/keyflip
entry=$data/applications/keyflip.desktop
icon=$data/icons/hicolor/256x256/apps/keyflip.png
rule=/etc/udev/rules.d/60-keyflip.rules

# Asks a running KeyFlip to exit.
stop() {
    if [ -x "$app" ] && "$app" --quit 2>/dev/null; then
        sleep 1
    fi
}

# Wayland only: lets the logged-in user create a virtual keyboard.
allow_keys() {
    if [ -z "${WAYLAND_DISPLAY:-}" ] || [ -w /dev/uinput ]; then
        return
    fi
    echo "On Wayland, KeyFlip needs permission to press keys (/dev/uinput)."
    echo "Other programs you run will be able to press keys too. sudo adds $rule:"
    if sudo sh -c "install -m644 60-keyflip.rules '$rule' && udevadm control --reload &&
        modprobe uinput && udevadm trigger --settle --sysname-match=uinput"; then
        return
    fi
    echo "That did not work, so KeyFlip cannot run on Wayland yet."
}

case "${1:-}" in
--uninstall)
    stop
    rm -f "$app" "$entry" "$icon" "$config/autostart/keyflip.desktop"
    if [ -e "$rule" ]; then
        echo "sudo is needed to remove $rule:"
        sudo rm -f "$rule" || true
    fi
    echo "KeyFlip has been removed. Your settings are still in $config/keyflip."
    ;;
"")
    cd "$(dirname "$0")"
    stop
    mkdir -p "$bin" "$(dirname "$entry")" "$(dirname "$icon")"
    # Replace the file instead of writing into a program that may be running.
    cp keyflip "$app.new"
    chmod 755 "$app.new"
    mv -f "$app.new" "$app"
    cp keyflip.png "$icon"
    sed "s|^Exec=.*|Exec=\"$app\"|" keyflip.desktop > "$entry"
    echo "KeyFlip is installed in $app."
    allow_keys
    nohup "$app" >/dev/null 2>&1 &
    sleep 1
    if kill -0 $! 2>/dev/null; then
        echo "It is running. Select some text and press Win+Alt+Space."
    else
        echo "It could not start:"
        "$app" || true
    fi
    ;;
*)
    echo "Usage: $0 [--uninstall]" >&2
    exit 1
    ;;
esac
