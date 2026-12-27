"""Draws the textures of the Blocks style. Everything comes from seeded noise and the shapes below.

    venv/bin/python apps/desktop/scripts/blocks/build_textures.py      (needs pillow)

Faces (stone, slate) are black and white pixels with a little alpha, laid over any colour, so
one file serves grey, accent and red buttons alike.
"""
import random
from pathlib import Path

from PIL import Image

OUT = Path(__file__).parent.parent.parent / "src" / "styles" / "blocks"


def noise(rnd, w, h, cell_x, cell_y):
    """Smooth value noise that repeats at the edges, 0 to 1."""
    gw, gh = w // cell_x, h // cell_y
    g = [[rnd.random() for _ in range(gw)] for _ in range(gh)]
    ease = lambda t: t * t * (3 - 2 * t)
    out = [[0.0] * w for _ in range(h)]
    for y in range(h):
        for x in range(w):
            fx, fy = x / cell_x, y / cell_y
            x0, y0 = int(fx), int(fy)
            tx, ty = ease(fx - x0), ease(fy - y0)
            p = lambda i, j: g[(y0 + j) % gh][(x0 + i) % gw]
            out[y][x] = (p(0, 0) * (1 - tx) + p(1, 0) * tx) * (1 - ty) + (p(0, 1) * (1 - tx) + p(1, 1) * tx) * ty
    return out


def rank(field):
    """Replace values by their rank, so that each tone covers a known share of the tile."""
    flat = sorted((v, x, y) for y, r in enumerate(field) for x, v in enumerate(r))
    n = len(flat)
    out = [[0.0] * len(field[0]) for _ in field]
    for i, (_, x, y) in enumerate(flat):
        out[y][x] = i / n
    return out


def save(img, name):
    path = OUT / f"{name}.png"
    img.save(path, optimize=True)
    print(path.name, img.size, path.stat().st_size, "bytes")


def earth():
    rnd = random.Random(23)
    n = 32
    big = noise(rnd, n, n, 8, 8)
    small = noise(rnd, n, n, 2, 2)
    field = rank([[big[y][x] * 0.45 + small[y][x] * 0.75 + rnd.random() * 0.4 for x in range(n)] for y in range(n)])
    tones = [(0.13, "#2e2017"), (0.40, "#3b2a1e"), (0.74, "#473324"), (0.93, "#543e2c"), (1.0, "#644b36")]
    img = Image.new("RGB", (n, n))
    for y in range(n):
        for x in range(n):
            img.putpixel((x, y), hexrgb(next(c for t, c in tones if field[y][x] <= t)))
    # A few pebbles, lit from the top left.
    for _ in range(4):
        x, y = rnd.randrange(n), rnd.randrange(n)
        w = rnd.choice((2, 2, 3))
        for i in range(w):
            img.putpixel(((x + i) % n, y), hexrgb("#5d5248" if i < w - 1 else "#4f453d"))
            img.putpixel(((x + i) % n, (y + 1) % n), hexrgb("#40372f"))
            img.putpixel(((x + i) % n, (y + 2) % n), hexrgb("#281b13"))
    save(img.quantize(16), "earth")


def hexrgb(h):
    return tuple(int(h[i : i + 2], 16) for i in (1, 3, 5))


def overlay(name, n, field, steps):
    """steps: (share, white or black, alpha)"""
    img = Image.new("LA", (n, n), (0, 0))
    for y in range(n):
        for x in range(n):
            _, tone, a = next(s for s in steps if field[y][x] <= s[0])
            img.putpixel((x, y), (tone, a))
    save(img, name)


def stone():
    rnd = random.Random(5)
    n = 32
    a = noise(rnd, n, n, 8, 2)
    b = noise(rnd, n, n, 4, 2)
    field = rank([[a[y][x] * 0.6 + b[y][x] * 0.5 + rnd.random() * 0.25 for x in range(n)] for y in range(n)])
    overlay("stone", n, field, [(0.10, 0, 30), (0.34, 0, 15), (0.70, 0, 0), (0.92, 255, 11), (1, 255, 24)])


def slate():
    """Layered rock for panels: long, quiet streaks that text can sit on."""
    rnd = random.Random(41)
    n = 32
    a = noise(rnd, n, n, 8, 2)
    b = noise(rnd, n, n, 4, 1)
    field = rank([[a[y][x] * 0.6 + b[y][x] * 0.5 + rnd.random() * 0.2 for x in range(n)] for y in range(n)])
    overlay("slate", n, field, [(0.08, 0, 26), (0.28, 0, 11), (0.80, 0, 0), (0.96, 255, 4), (1, 255, 9)])


LOGO = """
.......##.......
.....######.....
...##########...
.##############.
################
################
################
################
################
################
################
################
.##############.
...##########...
.....######.....
.......##.......
"""
# o: holes in the stone, i: their lit rim.
HOLES = """
................
......oo........
.....oooi..oo...
...........oi...
................
....o........o..
..o.oi.....o.oi.
.ooi.......oi...
.ooi.........o..
..oi......o..oi.
......o...oi....
...o..oi.....o..
...oi.....o..i..
.......o........
................
................
"""


def logo():
    n = 16
    shape = LOGO.split()
    holes = HOLES.split()
    mask = Image.new("LA", (n, n), (255, 0))
    shade = Image.new("LA", (n, n), (0, 0))
    for y in range(n):
        for x in range(n):
            if shape[y][x] != "#":
                continue
            mask.putpixel((x, y), (255, 255))
            d = abs(x - 7.5)
            top = y < 8 - d / 2 + 0.4
            tone = (255, 70) if top else (0, 22) if x < 8 else (0, 88)
            edge = not top and y - 1 < 8 - d / 2 + 0.4
            if edge:
                tone = (255, 120) if x < 8 else (255, 24)
            if holes[y][x] == "o":
                tone = (0, 150 if x < 8 or top else 185)
            elif holes[y][x] == "i":
                tone = (255, 110)
            shade.putpixel((x, y), tone)
    save(mask, "logo-shape")
    save(shade, "logo-shade")


earth()
stone()
slate()
logo()
