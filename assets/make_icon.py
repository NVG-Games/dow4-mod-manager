"""Draws the application icon: an amber gear (mods) with a green "on" light in a dark tile.

Usage: python assets/make_icon.py        (needs Pillow; writes assets/icon.png and assets/icon.ico)
"""
import math
import os
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
S = 1024  # drawn large, then scaled down for each icon size

TILE_TOP, TILE_BOTTOM, TILE_EDGE = (0x2B, 0x31, 0x3D), (0x15, 0x18, 0x1E), (0x45, 0x4D, 0x5E)
AMBER, AMBER_DARK = (0xF0, 0xB0, 0x44), (0xC9, 0x86, 0x22)
GREEN, GREEN_GLOW = (0x4F, 0xD0, 0x95), (0x2A, 0x7A, 0x58)


def tile():
    gradient = Image.new("RGB", (1, S))
    for y in range(S):
        t = y / (S - 1)
        gradient.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TILE_TOP, TILE_BOTTOM)))
    gradient = gradient.resize((S, S))
    mask = Image.new("L", (S, S), 0)
    pad, radius = int(S * 0.04), int(S * 0.22)
    ImageDraw.Draw(mask).rounded_rectangle([pad, pad, S - pad, S - pad], radius, fill=255)
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(gradient, (0, 0), mask)
    ImageDraw.Draw(out).rounded_rectangle([pad, pad, S - pad, S - pad], radius, outline=TILE_EDGE + (255,), width=int(S * 0.012))
    return out


def gear_points(cx, cy, r_root, r_tip, teeth):
    """Outline of a gear with flat-topped teeth."""
    pts = []
    step = 2 * math.pi / teeth
    for i in range(teeth):
        a = i * step - math.pi / 2
        for frac, r in ((-0.30, r_root), (-0.17, r_tip), (0.17, r_tip), (0.30, r_root)):
            ang = a + frac * step
            pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    return pts


def draw():
    img = tile()
    d = ImageDraw.Draw(img)
    c = S / 2
    # gear with a slightly darker lower-right edge for depth
    d.polygon(gear_points(c + S * 0.008, c + S * 0.012, S * 0.285, S * 0.385, 8), fill=AMBER_DARK)
    d.polygon(gear_points(c, c, S * 0.285, S * 0.385, 8), fill=AMBER)
    hole = S * 0.165
    d.ellipse([c - hole, c - hole, c + hole, c + hole], fill=TILE_BOTTOM)
    glow = S * 0.115
    d.ellipse([c - glow, c - glow, c + glow, c + glow], fill=GREEN_GLOW)
    light = S * 0.088
    d.ellipse([c - light, c - light, c + light, c + light], fill=GREEN)
    return img


def main():
    big = draw()
    big.resize((256, 256), Image.LANCZOS).save(os.path.join(HERE, "icon.png"))
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    big.resize((256, 256), Image.LANCZOS).save(os.path.join(HERE, "icon.ico"), sizes=[(s, s) for s in sizes])


if __name__ == "__main__":
    main()
