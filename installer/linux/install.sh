#!/bin/sh
# Installs KeyFlip for the current user; no root needed.
#   ./install.sh               install or update, then start KeyFlip
#   ./install.sh --uninstall   remove it (your settings are kept)
set -eu

bin=$HOME/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
app=$bin/keyflip
entry=$data/applications/keyflip.desktop
icon=$data/icons/hicolor/256x256/apps/keyflip.png

# Asks a running KeyFlip to exit.
stop() {
    if [ -x "$app" ] && "$app" --quit 2>/dev/null; then
        sleep 1
    fi
}

case "${1:-}" in
--uninstall)
    stop
    rm -f "$app" "$entry" "$icon" "$config/autostart/keyflip.desktop"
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
