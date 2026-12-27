"""Every size of the logo, from the two pictures in art/logo. Needs Pillow.

    python art/logo.py
"""
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "apps/desktop/src-tauri/icons"
ASSETS = ROOT / "apps/desktop/src/assets"
BLOCKS = ROOT / "apps/desktop/src/styles/blocks"

mark = Image.open(ROOT / "art/logo/icon.png").convert("RGBA")
word = Image.open(ROOT / "art/logo/wordmark.png").convert("RGBA")


def fit(im, w, h, margin=0.0):
    """The picture in the middle of a canvas, as big as it goes."""
    inner = (w * (1 - 2 * margin), h * (1 - 2 * margin))
    k = min(inner[0] / im.width, inner[1] / im.height)
    small = im.resize((max(1, round(im.width * k)), max(1, round(im.height * k))), Image.LANCZOS)
    if h <= 48:
        # The thin white line would melt into the blue.
        small = small.filter(ImageFilter.UnsharpMask(0.6, 70, 0))
    out = Image.new("RGBA", (w, h))
    out.alpha_composite(small, ((w - small.width) // 2, (h - small.height) // 2))
    return out


def square(size):
    return fit(mark, size, size, 0 if size <= 64 else 0.04)


def pixels(im, h):
    """Drawn again with a few big pixels, for the Blocks style."""
    w = round(h * im.width / im.height)
    small = im.resize((w, h), Image.BOX).filter(ImageFilter.UnsharpMask(0.8, 60, 0))
    alpha = small.getchannel("A").point(lambda a: 255 if a >= 120 else 0)
    flat = small.convert("RGB").quantize(12, dither=Image.Dither.NONE).convert("RGBA")
    flat.putalpha(alpha)
    clear = Image.new("RGBA", flat.size)
    clear.paste(flat, mask=alpha)
    return clear


def main():
    ASSETS.mkdir(exist_ok=True)
    for name, size in (("32x32", 32), ("128x128", 128), ("128x128@2x", 256), ("icon", 512)):
        square(size).save(ICONS / f"{name}.png", optimize=True)
    sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    ico = [square(s) for s in sizes]
    ico[0].save(ICONS / "icon.ico", sizes=[(s, s) for s in sizes], append_images=ico[1:])
    # macOS leaves some air around an icon.
    mac = [fit(mark, s, s, 0.09) for s in (1024, 512, 256, 128, 64, 32)]
    mac[0].save(ICONS / "icon.icns", append_images=mac[1:])
    square(64).save(ROOT / "apps/desktop/public/icon.png", optimize=True)
    square(256).save(ASSETS / "logo.webp", quality=90, method=6)
    h = 160
    fit(word, round(h * word.width / word.height), h).save(ASSETS / "wordmark.webp", quality=90, method=6)
    pixels(mark, 16).save(BLOCKS / "logo.png", optimize=True)
    pixels(word, 16).save(BLOCKS / "wordmark.png", optimize=True)
    fit(word, 960, round(960 * word.height / word.width)).save(ROOT / "docs/images/logo.png", optimize=True)


main()
