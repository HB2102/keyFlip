"""Generates the icons in assets/ (requires Pillow: `pip install pillow`).

    python tools/make_icons.py

Icons are drawn at 8x size and downsampled, one image per size, so small tray
sizes stay crisp. The glyph is a keycap with two opposite arrows ("flip").
"""

from pathlib import Path

from PIL import Image, ImageDraw

ASSETS = Path(__file__).resolve().parent.parent / "assets"
SS = 8  # supersampling factor

TRAY_SIZES = [16, 20, 24, 32, 40, 48]
APP_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def arrows(draw, s, color, inset):
    """Two horizontal arrows: top one points right, bottom one points left."""
    w = s * 0.075  # stroke width
    left, right = s * inset, s * (1 - inset)
    head = s * 0.17
    for y, direction in ((s * 0.38, 1), (s * 0.62, -1)):
        draw.line([(left, y), (right, y)], fill=color, width=max(1, round(w)))
        tip = right if direction == 1 else left
        back = tip - direction * head
        draw.polygon([(tip + direction * w * 0.6, y), (back, y - head * 0.8), (back, y + head * 0.8)], fill=color)


def tray_glyph(size, rgb, alpha):
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    color = (*rgb, alpha)
    stroke = max(SS, round(s * 0.085))
    pad = s * 0.06
    d.rounded_rectangle([pad, pad, s - pad, s - pad], radius=s * 0.2, outline=color, width=stroke)
    arrows(d, s, color, inset=0.25)
    return img.resize((size, size), Image.LANCZOS)


def app_glyph(size):
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    pad = s * 0.04
    d.rounded_rectangle([pad, pad, s - pad, s - pad], radius=s * 0.22, fill=(37, 99, 235, 255))
    arrows(d, s, (255, 255, 255, 255), inset=0.24)
    return img.resize((size, size), Image.LANCZOS)


def save_ico(path, images):
    images = sorted(images, key=lambda im: im.width, reverse=True)
    images[0].save(path, format="ICO", sizes=[im.size for im in images], append_images=images[1:])
    print(f"wrote {path.relative_to(ASSETS.parent)} ({path.stat().st_size} bytes)")


def main():
    ASSETS.mkdir(exist_ok=True)
    white, black = (255, 255, 255), (32, 32, 32)
    save_ico(ASSETS / "tray-dark.ico", [tray_glyph(n, white, 255) for n in TRAY_SIZES])
    save_ico(ASSETS / "tray-dark-paused.ico", [tray_glyph(n, white, 100) for n in TRAY_SIZES])
    save_ico(ASSETS / "tray-light.ico", [tray_glyph(n, black, 255) for n in TRAY_SIZES])
    save_ico(ASSETS / "tray-light-paused.ico", [tray_glyph(n, black, 90) for n in TRAY_SIZES])
    save_ico(ASSETS / "keyflip.ico", [app_glyph(n) for n in APP_SIZES])
    app_glyph(256).save(ASSETS / "keyflip.png")
    # Linux tray: raw ARGB pixels, one size after the other (see src/linux/tray.rs).
    argb = [Image.merge("RGBA", [im.getchannel(c) for c in "ARGB"]).tobytes() for im in map(app_glyph, (22, 32, 48))]
    (ASSETS / "tray-linux.argb").write_bytes(b"".join(argb))


if __name__ == "__main__":
    main()
