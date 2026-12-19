#!/bin/sh
# Builds the Linux release files into dist/:
#   keyflip_amd64.deb             Debian, Ubuntu, Mint (needs dpkg-deb)
#   keyflip-linux-x86_64.tar.gz   any distribution, with install.sh
#   SHA256SUMS-linux.txt          checksums
#
#   rustup target add x86_64-unknown-linux-musl
#   sh tools/package.sh
#
# Set KEYFLIP_BIN to package an existing binary instead of building one.
set -eu
cd "$(dirname "$0")/.."

# Cargo.toml is the only place where the version is written.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target=x86_64-unknown-linux-musl
if [ -z "${KEYFLIP_BIN:-}" ]; then
    cargo build --release --locked --target "$target"
    KEYFLIP_BIN=target/$target/release/keyflip
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

# ---- .deb ----
deb=$work/deb
install -Dm755 "$KEYFLIP_BIN" "$deb/usr/bin/keyflip"
install -Dm644 installer/linux/keyflip.desktop "$deb/usr/share/applications/keyflip.desktop"
install -Dm644 assets/keyflip.png "$deb/usr/share/icons/hicolor/256x256/apps/keyflip.png"
install -Dm644 installer/linux/60-keyflip.rules "$deb/usr/lib/udev/rules.d/60-keyflip.rules"
install -Dm644 LICENSE "$deb/usr/share/doc/keyflip/copyright"
mkdir -p "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<EOF
Package: keyflip
Version: $version
Architecture: amd64
Maintainer: HB2102 <125037978+HB2102@users.noreply.github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Recommends: libnotify-bin, xdg-utils
Section: utils
Priority: optional
Homepage: https://github.com/HB2102/keyFlip
Description: Fix text typed in the wrong keyboard layout (Persian/English)
 Select the text, or nothing to fix the last word, and press Win+Alt+Space.
 KeyFlip converts it and switches the keyboard layout. Works on X11, and on
 GNOME with Wayland.
EOF
# Applies the uinput rule without a restart.
cat > "$deb/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/udev ]; then
    udevadm control --reload || true
    modprobe uinput || true
    udevadm trigger --sysname-match=uinput || true
fi
EOF
chmod 755 "$deb/DEBIAN/postinst"
chmod 755 "$deb/DEBIAN"
dpkg-deb --root-owner-group -Zxz --build "$deb" dist/keyflip_amd64.deb >/dev/null

# ---- .tar.gz ----
tar_dir=$work/keyflip
mkdir "$tar_dir"
install -m755 "$KEYFLIP_BIN" "$tar_dir/keyflip"
install -m755 installer/linux/install.sh "$tar_dir/install.sh"
install -m644 installer/linux/keyflip.desktop installer/linux/60-keyflip.rules \
    assets/keyflip.png LICENSE "$tar_dir/"
tar -C "$work" --owner=0 --group=0 --numeric-owner -czf dist/keyflip-linux-x86_64.tar.gz keyflip

cd dist
sha256sum keyflip_amd64.deb keyflip-linux-x86_64.tar.gz > SHA256SUMS-linux.txt
echo "KeyFlip $version"
ls -l keyflip_amd64.deb keyflip-linux-x86_64.tar.gz
