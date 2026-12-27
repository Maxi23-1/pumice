"""Builds "Pumice Pixel" (regular and bold) from glyphs.txt.

    python -m venv venv && venv/bin/pip install fonttools brotli
    venv/bin/python apps/desktop/scripts/blocks/build_font.py

One drawn pixel is 128 font units and the em is 8 pixels, so `font-size: 16px` gives pixels of
exactly 2x2. Bold is the regular glyph smeared one pixel to the right, except for the letters drawn in bold.txt.

Every style is written twice. The "crisp" file carries the same outlines again as COLR layers in the
text colour: DirectWrite draws colour layers without its ClearType filter, which would otherwise
smear every vertical edge over the neighbouring pixels.
"""
import sys
import unicodedata
from pathlib import Path

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

HERE = Path(__file__).parent
OUT = HERE.parent.parent / "src" / "styles" / "blocks"
PX = 128
CAP = 7  # rows above the baseline

Pixels = frozenset  # of (x, y); y = 0 is the row that stands on the baseline, growing upwards


def load(name="glyphs.txt"):
    glyphs = {}
    alias = {}
    for line in (HERE / name).read_text("utf8").splitlines():
        if not line or (line.startswith("# ") and not line[2:3].isdigit()):
            continue
        ch, *rest = line.split(" ")
        if ch.startswith("U+"):
            ch = chr(int(ch[2:], 16))
        if rest[0] == "=":
            alias[ch] = rest[1]
            continue
        top, rows = int(rest[0]), rest[1:]
        if len({len(r) for r in rows}) != 1:
            raise SystemExit(f"uneven rows in {ch}")
        cells = {(x, CAP - 1 - top - i) for i, r in enumerate(rows) for x, c in enumerate(r) if c == "#"}
        glyphs[ch] = (cells, len(rows[0]) + 1)
    for ch, of in alias.items():
        glyphs[ch] = glyphs[of]
    return glyphs


# Marks: rows from top to bottom, and where they go.
ABOVE = {
    "\u0300": ["#.", ".#"],
    "\u0301": [".#", "#."],
    "\u0302": [".#.", "#.#"],
    "\u0303": [".#.#", "#.#."],
    "\u0304": ["###"],
    "\u0306": ["#..#", ".##."],
    "\u0307": ["#"],
    "\u0308": ["#.#"],
    "\u030a": [".#.", "#.#", ".#."],
    "\u030b": [".#.#", "#.#."],
    "\u030c": ["#.#", ".#."],
}
BELOW = {
    "\u0327": [".#", "#."],
    "\u0326": [".#", "#."],
    "\u0328": ["#.", ".#"],
}
SPECIAL = {"ď", "ť", "ľ", "Ľ"}  # The caron of these is an apostrophe at the side.


def compose(glyphs, ch):
    d = unicodedata.normalize("NFD", ch)
    if len(d) != 2 or d[0] not in glyphs:
        return None
    base, mark = d
    cells, adv = glyphs[{"i": "ı", "j": "ȷ", "і": "ı"}.get(base, base) if mark in ABOVE else base]
    cells = set(cells)
    w = adv - 1
    if ch in SPECIAL:
        extra = {(w + (0 if ch != "Ľ" else -1), y) for y in (5, 6)}
        return cells | extra, adv + (0 if ch == "Ľ" else 1)
    if ch == "ģ":
        rows, bottom = ABOVE["\u0301"], 6
    elif mark in ABOVE:
        rows = ABOVE[mark]
        top = max(y for _, y in cells)
        bottom = top + (1 if len(rows) == 3 else 2)
    elif mark in BELOW:
        rows = BELOW[mark]
        low = min(y for _, y in cells)
        bottom = low - len(rows)
        if mark == "\u0326" and low < 0:
            bottom = low - len(rows)
    else:
        return None
    mw = len(rows[0])
    x0 = (w - mw) / 2
    x0 = int(x0) if mark not in ("\u0301",) else int(x0 + 0.5)
    if mark == "\u0328":
        x0 = w - 2
    if ch == "ŗ":
        x0 = 0
    shift = max(0, -x0)
    cells = {(x + shift, y) for x, y in cells}
    x0 += shift
    over = max(0, x0 + mw - (w + shift))
    for i, r in enumerate(rows):
        for x, c in enumerate(r):
            if c == "#":
                cells.add((x0 + x, bottom + len(rows) - 1 - i))
    return cells, adv + shift + over


def outline(cells):
    """Trace the union of the pixels, so that neighbours never show a seam."""
    nxt = {}
    for x, y in cells:
        for inside, a, b in (
            ((x, y + 1), (x, y + 1), (x + 1, y + 1)),
            ((x + 1, y), (x + 1, y + 1), (x + 1, y)),
            ((x, y - 1), (x + 1, y), (x, y)),
            ((x - 1, y), (x, y), (x, y + 1)),
        ):
            if inside not in cells:
                nxt.setdefault(a, []).append(b)
    contours = []
    while nxt:
        start = min(nxt)
        path = [start]
        d = None
        cur = start
        while True:
            options = nxt[cur]
            if len(options) > 1 and d:
                # Two pixels touch at a corner: turn right, which keeps them separate shapes.
                right = (d[1], -d[0])
                step = next((o for o in options if (o[0] - cur[0], o[1] - cur[1]) == right), options[0])
            else:
                step = options[0]
            options.remove(step)
            if not options:
                del nxt[cur]
            d = (step[0] - cur[0], step[1] - cur[1])
            cur = step
            if cur == start:
                break
            path.append(cur)
        n = len(path)
        contours.append([p for i, p in enumerate(path) if not collinear(path[i - 1], p, path[(i + 1) % n])])
    return contours


def collinear(a, b, c):
    return (b[0] - a[0]) * (c[1] - b[1]) == (b[1] - a[1]) * (c[0] - b[0])


def build(glyphs, bold, crisp, drawn=None):
    order, cmap, table, metrics = [".notdef"], {}, {}, {}
    box = {(x, y) for x in range(5) for y in range(7) if x in (0, 4) or y in (0, 6)}
    entries = [(".notdef", box, 6)]
    for ch, (cells, adv) in sorted(glyphs.items()):
        name = f"u{ord(ch):04X}"
        order.append(name)
        cmap[ord(ch)] = name
        if bold and ch in drawn:
            cells, adv = drawn[ch]
        elif bold and cells:
            cells = set(cells) | {(x + 1, y) for x, y in cells}
            adv += 1
        entries.append((name, cells, adv))
    for name, cells, adv in entries:
        pen = TTGlyphPen(None)
        for c in outline(set(cells)):
            pen.moveTo((c[0][0] * PX, c[0][1] * PX))
            for p in c[1:]:
                pen.lineTo((p[0] * PX, p[1] * PX))
            pen.closePath()
        g = pen.glyph()
        table[name] = g
        metrics[name] = (adv * PX, min((x for x, _ in cells), default=0) * PX)
    fb = FontBuilder(8 * PX, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(table)
    fb.setupHorizontalMetrics(metrics)
    # Ten rows a line: eight above the baseline and two below.
    fb.setupHorizontalHeader(ascent=8 * PX, descent=-2 * PX)
    style = "Bold" if bold else "Regular"
    fb.setupNameTable(
        {
            "familyName": "Pumice Pixel",
            "styleName": style,
            "uniqueFontIdentifier": f"PumicePixel-{style}-1",
            "fullName": f"Pumice Pixel {style}",
            "psName": f"PumicePixel-{style}",
            "version": "Version 1.0",
            "copyright": "Drawn for the Pumice launcher. GPL-3.0-or-later with font exception.",
        }
    )
    fb.setupOS2(
        version=4,
        sTypoAscender=8 * PX, sTypoDescender=-2 * PX, sTypoLineGap=0, usWinAscent=11 * PX, usWinDescent=3 * PX,
        sxHeight=5 * PX, sCapHeight=7 * PX, usWeightClass=700 if bold else 400, fsSelection=0xA0 if bold else 0xC0,
    )
    fb.setupHead(unitsPerEm=8 * PX, macStyle=1 if bold else 0, created=0, modified=0)
    fb.setupPost()
    fb.font["head"].modified = 0
    if crisp:
        text_colour = 0xFFFF
        fb.font["COLR"] = buildCOLR({n: [(n, text_colour)] for n, c, _ in entries if c}, version=0)
        fb.font["CPAL"] = buildCPAL([[(1, 1, 1, 1)]])
    fb.font.recalcTimestamp = False
    fb.font.flavor = "woff2"
    path = OUT / f"pumice-pixel{'-bold' if bold else ''}{'-crisp' if crisp else ''}.woff2"
    fb.font.save(path)
    print(path.name, len(order), "glyphs", path.stat().st_size, "bytes")


def main():
    glyphs = load()
    for code in [*range(0xC0, 0x180), 0x218, 0x219, 0x21A, 0x21B, *range(0x400, 0x460), 0x1E9E]:
        ch = chr(code)
        if ch not in glyphs and (made := compose(glyphs, ch)):
            glyphs[ch] = made
    glyphs["ẞ"] = glyphs["ß"]
    for ch, w in {" ": 4, "\u00a0": 4, "\u2009": 2, "\u202f": 2, "\u2002": 4, "\u2003": 8, "\u200b": 0}.items():
        glyphs[ch] = (set(), w)
    del glyphs["ȷ"]
    want = [*range(0x20, 0x7F), *range(0xA0, 0x180), *range(0x410, 0x450)]
    missing = [chr(c) for c in want if chr(c) not in glyphs and c != 0xAD and unicodedata.category(chr(c)) != "Sk"]
    if missing:
        print("missing:", " ".join(missing), file=sys.stderr)
    drawn = load("bold.txt")
    drawn["М"] = drawn["M"]
    OUT.mkdir(parents=True, exist_ok=True)
    for bold in (False, True):
        for crisp in (False, True):
            build(glyphs, bold, crisp, drawn)


main()
