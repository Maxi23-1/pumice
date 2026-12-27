"""Icons of instances: little block models and upright pixel drawings, on a transparent ground.

    blender -b --factory-startup -P art/icons.py -- <folder> [name ...]
"""
import math
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import voxel as vx  # noqa: E402

C = {
    "g": "#6fb63f #63a838 #7dc44c", "G": "#3f8a3a #387d34 #489644", "d": "#80593a #734e32 #8c6442", "s": "#9aa0a8 #8b9199 #a8aeb6", "S": "#5a606c #505661 #656b78",
    "w": "#ffffff #f2f6fc", "k": "#2a2d36 #23262e", "b": "#8a5f38 #7b5330 #986b42", "B": "#5b3d26 #503520 #68472e", "p": "#c8996a #bb8c5e #d4a677",
    "y": "#ffd34d #f7c538 #ffe071", "o": "#ff9432 #f58523 #ffa54d", "r": "#ea4a45 #dc3d39 #f35d57", "R": "#a82f36 #9a282f #b63941", "m": "#ff8fbd #ffa6cb #f57cae", "v": "#9a63f2 #8a52e4 #aa78fa",
    "V": "#5b3aa6 #503296 #6846b8", "c": "#46d3f2 #30c2e4 #6be0f8", "C": "#1f8fb8 #1a80a6 #2a9ec8", "u": "#3f7ff0 #346fdd #5590fa", "U": "#274fa8 #214596 #315bb8", "t": "#35c9a5 #2ab693 #52d8b7", "n": "#f0dcae #e6cf9c #f8e7c0",
    "i": "#bfe7fb #a9dcf5 #d6f1ff", "e": "#d9dde4 #cbd0d8 #e8ebf0", "a": "#c9653c #ba5933 #d67449", "z": "#1a0f2e #221539",
}
GLOW = {"Y": ("#ffc24a", 1.6), "O": ("#ff8a1e #ff7a10 #ff9c36", 1.0), "P": ("#b07cff #c49bff #9a63f5", 0.8), "Q": ("#5fe6ff #8df0ff", 0.8), "L": ("#ffe9a8", 1.3)}


def palette():
    p = vx.Palette()
    for k, v in C.items():
        p.add(k, v, soft=0.03)
    for k, (v, g) in GLOW.items():
        p.add(k, v, glow=g, soft=0.02)
    return p


def vol(x=20, y=20, z=22, seed=3):
    return vx.Volume(x, y, z, palette(), seed)


# ---- upright drawings: one letter per block, looked at from the front ------------------------

SPRITES = {
    "sword": """
.............kkk
............keek
...........keek.
..........keek..
.........keek...
........keek....
.......keek.....
.kk...keek......
.kck.keek.......
..kckeek........
..kkcek.........
...kckck........
..kbkkkck.......
.kbk...kk.......
kyk.............
kk..............""",
    "pickaxe": """
....kkkkk.......
...kcccccckk....
....kkkkcccck...
.......kbkcck...
......kbk.kcck..
.....kbk...kck..
....kbk....kcck.
...kbk......kck.
..kbk.......kck.
.kbk........kck.
kbk.........kk..
kk..............""",
    "axe": """
.......kkkk.....
......keeeek....
.....keeeeeek...
.....keeekbbk...
......kekbkeek..
.......kbkeeek..
......kbk.keek..
.....kbk...kk...
....kbk.........
...kbk..........
..kbk...........
.kbk............
kbk.............
kk..............""",
    "shield": """
.kkkkkkkkkkkk.
kuuuuukkwwwwwk
kuuuuuuwwwwwwk
kuuuuuuwwwwwwk
kuuuuyyyywwwwk
kuuuyyyyyywwwk
kwwwyyyyyyuuuk
kwwwwyyyyuuuuk
.kwwwwwuuuuuk.
.kwwwwwuuuuuk.
..kwwwwuuuuk..
...kwwwuuuk...
....kwwuuk....
.....kkkk.....""",
    "bow": """
.....kkkkk......
....kbbbbbk.....
.....kkkkbbk....
.......ekkbbk...
........e.kbbk..
.........e.kbk..
..........e.kbk.
...........ekbk.
..........e.kbk.
.........e..kbk.
........e..kbbk.
.......e..kbbk..
......ekkkbbk...
.....kbbbbbk....
......kkkkk.....""",
    "potion": """
.....kkkk.....
.....kbbk.....
....kkkkkk....
.....kiik.....
.....kiik.....
....kiiiik....
...kiiiiiik...
..kimmmmmmik..
.kimmwmmmmmik.
.kmmwmmmmmmmk.
.kmmmmmmmwmmk.
.kmmmmmmmmmmk.
..kmmmmmmmmk..
...kkmmmmkk...
.....kkkk.....""",
    "apple": """
.......kk.....
......kbkgg...
......kbgGg...
...kkkkbkkkk..
..krrrrkrrrrk.
.krrwrrrrrrrrk
.krwwrrrrrrrrk
.krwrrrrrrrrrk
.krrrrrrrrrrRk
.krrrrrrrrrrRk
..krrrrrrrrRk.
..krrrrrrrRRk.
...krrRkrRRk..
....kkk.kkk...""",
    "book": """
.kkkkkkkkkkkk.
kvvvvvvvvvvvVk
kvvvvvvvvvvvVk
kvvyyyyyyyvvVk
kvvyvvvvvyvvVk
kvvyvvyvvyvvVk
kvvyvyyyvyvvVk
kvvyvvyvvyvvVk
kvvyvvvvvyvvVk
kvvyyyyyyyvvVk
kvvvvvvvvvvvVk
kVVVVVVVVVVVVk
kwwwwwwwwwwwwk
.kkkkkkkkkkkk.""",
    "key": """
...kkkkk........
..kyyyyyk.......
.kyyoooyyk......
kyyok.koyyk.....
kyok...koyk.....
kyok...koyk.....
kyyok.koyyk.....
.kyyoooyyyyk....
..kyyyyykyyyk...
...kkkkk.kyyyk..
..........kyyyk.
.........kykyyyk
..........k.kyyk
...........kykyk
............k.kk""",
    "heart": """
..kkkk...kkkk..
.krrrrk.krrrrk.
krrwwrrkrrrrrrk
krwwrrrrrrrrrrk
krwrrrrrrrrrrRk
krrrrrrrrrrrrRk
krrrrrrrrrrrrRk
.krrrrrrrrrrRk.
..krrrrrrrrRk..
...krrrrrrRk...
....krrrrRk....
.....krrRk.....
......kRk......
.......k.......""",
    "star": """
.......k.......
......kyk......
......kyk......
.....kyyyk.....
.....kyyyk.....
kkkkkyywyykkkkk
kyyyyywwyyyyyok
.kyyyywyyyyyok.
..kyyyyyyyyok..
...kyyyyyyok...
..kyyyyyyyyok..
..kyyyyokyyok..
.kyyyokk.kyyok.
.kyokk.....kok.
.kkk.........k.""",
    "bolt": """
......kkkkkk
.....kyyyyk.
....kyyyyk..
...kyyyyk...
..kyyyykkkk.
.kyyyyyyyyk.
.kkkkyyyyk..
...kyyyyk...
...kyyyk....
..kyyyk.....
..kyyk......
..kyk.......
..kk........""",
    "flame": """
......k.......
.....kOk......
.....kOOk.....
....kOOOk.k...
..k.kOOOOkOk..
.kOkOOOOOOOk..
.kOOOOYYOOOOk.
kOOOOYYYYOOOk.
kOOOYYYYYYOOOk
kOOYYYLLYYYOOk
kOOYYLLLLYYOOk
.kOYYLLLLYYOk.
..kOYYLLYYOk..
...kkkkkkkk...""",
    "rocket": """
............kkk
..........kkrrk
........kkrrrrk
.......kwwrrrk.
......kwwwwrrk.
.....kwwUUwwk..
..kkkwwUccUwk..
.krrkwwUccUwk..
krrkwwwwUUwk...
krkwwwwwwwk....
kkkkwwwwwk.....
..kOkwwkkk.....
.kOYkkkrrk.....
kOYOk.krrk.....
kOOk..krk......
.kk....k.......""",
    "crown": """
k......k......k
kyk...kyk...kyk
kyyk.kyyyk.kyyk
kyyykyyyyykyyyk
kyyyyyyyyyyyyyk
kyyyyyyyyyyyyok
kyryyyycyyyyrok
kyyyyyyyyyyyyok
koooooooooooook
kkkkkkkkkkkkkkk""",
    "trophy": """
...kkkkkkkkk...
kkkyyyyyyyyykkk
kykyywyyyyyokyk
kykyywyyyyyokyk
kykyywyyyyyokyk
kyykyyyyyyokyyk
.kyykyyyyokyyk.
..kkkyyyyokkk..
....kkyyokk....
......kyk......
......kok......
....kkkokkk....
...kbbbbbbbk...
...kbbbbbbbk...
...kkkkkkkkk...""",
    "note": """
.....kkkkkkkkk
.....kttttttk.
.....kttttttk.
.....ktkkkktk.
.....ktk..ktk.
.....ktk..ktk.
.....ktk..ktk.
.....ktk..ktk.
..kkkktkkkktk.
.kttttkttttk..
.kttttkttttk..
..kkkk.kkkk...""",
    "ghost": """
....kkkkkk....
..kkwwwwwwkk..
.kwwwwwwwwwwk.
.kwwwwwwwwwwk.
kwwkkwwwwkkwwk
kwwkkwwwwkkwwk
kwwkkwwwwkkwwk
kwwwwwwwwwwwwk
kwmmwwkkwwmmwk
kwwwwwkkwwwwek
kwwwwwwwwwwwek
kwwwwwwwwwwwek
kwwekwwwwkwwek
kwek.kwwk.kwek
.kk...kk...kk.""",
    "cat": """
kk..........kk
kok........kok
komok....komok
koookkkkkkoook
kooooooooooook
kookkoooookkok
koowkoooowkook
kooooommoooook
koowwwkkwwwook
.koowwwwwwook.
..kkwwwwwwkk..
....kkkkkk....""",
    "gear": """
.....kkkkk.....
..kk.keeek.kk..
.keekkeeekkeek.
.keeeeeeeeeeek.
..keeeessseek..
kkkeesskkseekkk
keeeesk..kseeek
keeesk....kseek
keeeesk..kseeek
kkkeeskkkseekkk
..keeessseeek..
.keeeeeeeeeeek.
.keekkeeekkeek.
..kk.keeek.kk..
.....kkkkk.....""",
    "map": """
kkkkk......kkkkk
knnnkkkkkkkknnnk
knnnnkggnnnknnnk
knggnkggggnkncck
kngggknnggnkcccn
knnggkrnnnnkcccn
knnnnknrrnnkncck
knncckknnrrknnnk
kncccknnnnnrrrnk
knccckngggnknrnk
knnnnkgggggknnrk
knnnkkkkkkkknnnk
kkkkk......kkkkk""",
    "moon": """
.....kkkk.....
...kkyyyk.....
..kyyyyk......
.kyyyyk.......
.kyyyyk.......
kyyyyyk.......
kyynyyk.......
kyyyyyyk....kk
kyyyyyyykkkkyk
.kyynyyyyyyyk.
.kyyyyyynyyyk.
..kyyyyyyyyk..
...kkyyyykk...
.....kkkk.....""",
}


def sprite(text):
    rows = [r for r in text.strip("\n").split("\n")]
    w, h = max(map(len, rows)), len(rows)
    v = vol(w + 2, 5, h + 2)
    for j, row in enumerate(rows):
        for i, ch in enumerate(row):
            if ch != ".":
                v.box(i + 1, 1, h - j, i + 1, 2 if ch == "k" else 3, h - j, ch)
    return v, 27


# ---- little models ---------------------------------------------------------------------------


def ground(v, n=16, top="g", under="d", deep=5, z=0, ragged=True, x0=2, y0=2):
    v.box(x0, y0, z, x0 + n - 1, y0 + n - 1, z + deep - 1, under)
    v.box(x0, y0, z + deep - 1, x0 + n - 1, y0 + n - 1, z + deep - 1, top)
    if ragged:
        for k in range(n):
            for a in ((x0 + k, y0), (x0, y0 + k), (x0 + n - 1, y0 + k), (x0 + k, y0 + n - 1)):
                if v.rng.random() < 0.55:
                    v.put(*a, z + deep - 2, top)
    return z + deep


def cube(top, side, cap=False, dots=None):
    def make():
        v = vol(16, 16, 16)
        v.box(0, 0, 0, 15, 15, 15, side)
        v.box(0, 0, 13 if cap else 15, 15, 15, 15, top)
        if cap:
            for k in range(16):
                for a in ((k, 0), (0, k), (15, k), (k, 15)):
                    v.box(*a, 13 - v.rng.integers(0, 3), *a, 15, top)
        if dots:
            for _ in range(15):
                f, a, b = v.rng.integers(0, 3), v.rng.integers(1, 13), v.rng.integers(1, 13)
                for da, db in ((0, 0), (1, 0), (0, 1), (1, 1), (2, 1))[: v.rng.integers(3, 6)]:
                    v.put(*[(a + da, 0, b + db), (15, a + da, b + db), (a + da, b + db, 15)][f], dots)
        return v, 45

    return make


def meadow():
    v = vol(20, 20, 24)
    z = ground(v)
    v.box(11, 11, z, 12, 12, z + 5, "b")
    v.ball(11.5, 11.5, z + 9, 5.2, "G", rough=0.8)
    for x, y, c in ((4, 5, "r"), (6, 3, "y"), (14, 4, "w"), (5, 13, "y"), (9, 5, "m")):
        v.put(x, y, z, "G")
        v.put(x, y, z + 1, c)
    return v, 45


def petal():
    v = vol(20, 20, 24)
    z = ground(v)
    v.box(9, 10, z, 10, 11, z + 5, "B")
    v.put(8, 10, z + 4, "B")
    v.ball(9.5, 10.5, z + 9, 5.6, "m", rough=0.9)
    for _ in range(16):
        v.put(2 + v.rng.integers(0, 16), 2 + v.rng.integers(0, 16), z - 1, "m")
    return v, 45


def frost():
    v = vol(20, 20, 26)
    z = ground(v, top="w", under="s")
    v.box(10, 10, z, 11, 11, z + 2, "B")
    for k in range(16):
        r = 6.2 * (1 - k / 16) * (1 if k % 4 < 2 else 0.8)
        for i in range(-7, 8):
            for j in range(-7, 8):
                if abs(i) + abs(j) * 0.95 <= r * 1.15:
                    v.put(10 + i, 10 + j, z + 2 + k, "w" if k % 4 == 1 or v.rng.random() < 0.12 else "G")
    return v, 45


def dune():
    v = vol(20, 20, 24)
    z = ground(v, top="n", under="n", ragged=False)
    v.box(9, 9, z, 11, 11, z + 12, "G")
    v.box(4, 9, z + 4, 8, 11, z + 6, "G"), v.box(4, 9, z + 6, 6, 11, z + 9, "G")
    v.box(12, 9, z + 6, 16, 11, z + 8, "G"), v.box(14, 9, z + 8, 16, 11, z + 11, "G")
    v.box(9, 9, z + 13, 11, 11, z + 13, "m")
    for _ in range(24):
        v.put(4 + v.rng.integers(0, 13), 9, z + v.rng.integers(0, 12), "g", over=True) if v.rng.random() < 0 else None
    return v, 45


def ember():
    v = vol(22, 22, 22)
    for k in range(17):
        r = 10.4 * (1 - k / 25) ** 1.5
        for i in range(-11, 11):
            for j in range(-11, 11):
                d = math.hypot(i + 0.5, j + 0.5)
                if d <= r + v.rng.random() * 0.8:
                    v.put(11 + i, 11 + j, k, "S" if v.rng.random() < 0.7 else "k")
    top = 16
    for i in range(-3, 3):
        for j in range(-3, 3):
            v.put(11 + i, 11 + j, top, "O")
    for a, wob in ((-0.5, 0.0), (-1.4, 1.0), (0.45, 2.0), (-2.3, 3.0)):
        for k in range(top, -1, -1):
            r = 10.4 * (1 - k / 25) ** 1.5
            b = a + 0.16 * math.sin(k * 0.8 + wob)
            for q in (-0.4, 0.4, 1.2):
                for w in (0, 0.09):
                    v.put(11 + math.cos(b + w) * (r + q - 0.4), 11 + math.sin(b + w) * (r + q - 0.4), k, "O" if v.rng.random() < 0.75 else "Y")
    return v, 45


def tide():
    v = vol(20, 20, 24)
    v.box(2, 2, 0, 17, 17, 6, "u")
    for x in range(2, 18):
        for y in range(2, 18):
            v.put(x, y, 6, "c" if math.sin(x * 0.8 + y * 0.45) > 0.3 else "u")
    for x in range(4, 16):
        w = 3 if 6 < x < 14 else 2 if x > 4 else 1
        v.box(x, 10 - w, 7, x, 10 + w, 8, "b")
        v.box(x, 10 - w - (x > 5), 9, x, 10 - w - (x > 5), 9, "p"), v.box(x, 10 + w + (x > 5), 9, x, 10 + w + (x > 5), 9, "p")
    v.box(10, 10, 8, 10, 10, 21, "B")
    for k in range(10):
        v.box(10 - 5 + k // 3, 9, 11 + k, 10 + 5 - k // 3, 9, 11 + k, "w" if k % 4 else "r")
    v.box(10, 10, 22, 13, 10, 23, "r")
    return v, 40


def gem():
    v = vol(20, 20, 24)
    z = ground(v, top="s", under="S", ragged=False, deep=4)
    for x, y, n, w in ((10, 10, 17, 2.4), (5, 7, 9, 1.4), (14, 6, 11, 1.5), (14, 14, 9, 1.3), (6, 14, 8, 1.2)):
        for k in range(n):
            q = w * min(1, (n - k) / (n * 0.35))
            v.box(x - q + (x - 10) * k * 0.04, y - q + (y - 10) * k * 0.04, z + k, x + q + (x - 10) * k * 0.04, y + q + (y - 10) * k * 0.04, z + k, "Q" if (k + x) % 5 == 0 else "c")
    return v, 45


def geode():
    v = vol(20, 20, 24)
    z = ground(v, top="S", under="S", ragged=False, deep=4)
    for x, y, n, w in ((9, 11, 16, 2.6), (14, 8, 12, 1.7), (5, 6, 10, 1.5), (13, 15, 9, 1.4), (4, 13, 8, 1.2)):
        for k in range(n):
            q = w * min(1, (n - k) / (n * 0.35))
            v.box(x - q + (x - 10) * k * 0.06, y - q + (y - 10) * k * 0.06, z + k, x + q + (x - 10) * k * 0.06, y + q + (y - 10) * k * 0.06, z + k, "P" if (k * 3 + x) % 4 else "v")
    return v, 45


def aurum():
    v = vol(20, 18, 18)
    v.box(2, 3, 0, 17, 14, 8, "b")
    v.box(2, 3, 9, 17, 14, 13, "p"), v.box(3, 4, 14, 16, 13, 14, "p")
    for x in (2, 17):
        for y in (3, 14):
            v.box(x, y, 0, x, y, 13, "y")
    v.box(2, 3, 8, 17, 14, 8, "B"), v.box(2, 3, 0, 17, 14, 0, "y"), v.box(2, 3, 13, 17, 3, 13, "y"), v.box(17, 3, 13, 17, 14, 13, "y")
    v.box(8, 2, 6, 11, 2, 10, "y"), v.box(9, 1, 7, 10, 1, 8, "k")
    return v, 40


def void():
    v = vol(22, 22, 24)
    for i in range(-10, 11):
        for j in range(-10, 11):
            for k in range(-10, 11):
                d = math.sqrt(i * i + j * j + k * k)
                if d <= 7.4:
                    v.put(11 + i, 11 + j, 12 + k, "v" if math.sin(k * 0.9 + i * 0.25) > 0.2 else "V")
    for a in range(720):
        b = math.radians(a / 2)
        for r in (9.2, 10.2):
            x, y = math.cos(b) * r, math.sin(b) * r
            v.put(11 + x, 11 + y, 12 + x * 0.32, "n" if r < 10 else "y")
    return v, 35


def timber():
    v = vol(22, 22, 24)
    z = ground(v, 18, deep=4)
    v.box(5, 7, z, 16, 16, z + 6, "p")
    for x in (5, 16):
        for y in (7, 16):
            v.box(x, y, z, x, y, z + 6, "B")
    for k in range(7):
        v.box(4, 5 + k, z + 6 + k, 17, 18 - k, z + 6 + k, "R")
        v.box(5, 7 + k, z + 6 + k, 16, 16 - k, z + 6 + k, "p") if k < 5 else None
        v.box(4, 5 + k, z + 6 + k, 4, 5 + k, z + 6 + k, "R")
    v.box(9, 7, z, 11, 7, z + 4, "B"), v.box(13, 7, z + 2, 14, 7, z + 4, "L"), v.box(6, 7, z + 2, 7, 7, z + 4, "L")
    v.box(16, 9, z + 2, 16, 11, z + 4, "L"), v.box(16, 13, z + 2, 16, 14, z + 4, "L")
    v.box(13, 13, z + 8, 14, 14, z + 14, "s")
    v.put(4, 4, z, "r"), v.put(17, 4, z, "y")
    return v, 45


def mushroom():
    v = vol(22, 22, 24)
    v.box(8, 8, 0, 13, 13, 10, "n")
    for i in range(-10, 11):
        for j in range(-10, 11):
            d = math.hypot(i, j)
            if d <= 9.8:
                k = int((1 - (d / 10.2) ** 2) ** 0.5 * 10)
                v.box(11 + i, 11 + j, 9 if d > 8 else 10, 11 + i, 11 + j, 10 + k, "r")
    for x, y, z in ((3, 9, 15), (10, 3, 14), (14, 4, 17), (8, 7, 19), (14, 12, 20), (18, 9, 15), (19, 15, 13), (6, 15, 17), (16, 5, 12)):
        for q in np.ndindex(3, 3, 3):
            a = (x + q[0], y + q[1], z + q[2])
            if all(0 <= c < s for c, s in zip(a, v.size)) and v.v[a]:
                v.put(*a, "w")
    v.box(9, 7, 4, 9, 7, 6, "k"), v.box(12, 7, 4, 12, 7, 6, "k")
    return v, 35


def slime():
    v = vol(18, 18, 18)
    v.box(1, 1, 0, 16, 16, 14, "t")
    for a in (1, 16):
        for b in (1, 16):
            v.box(a, b, 0, a, b, 14, None), v.box(a, 1, b - (b == 16) * 2 if b == 16 else 0, a, 16, b - (b == 16) * 2 if b == 16 else 0, None), v.box(1, a, 14 if b == 16 else 0, 16, a, 14 if b == 16 else 0, None)
    v.box(3, 1, 7, 5, 1, 10, "k"), v.box(12, 1, 7, 14, 1, 10, "k"), v.put(3, 1, 10, "w"), v.put(12, 1, 10, "w")
    v.box(7, 1, 4, 10, 1, 4, "k"), v.put(6, 1, 5, "k"), v.put(11, 1, 5, "k"), v.box(3, 1, 5, 4, 1, 5, "m"), v.box(13, 1, 5, 14, 1, 5, "m")
    return v, 28


def robot():
    v = vol(18, 16, 22)
    v.box(2, 3, 6, 15, 13, 16, "e"), v.box(3, 2, 8, 14, 2, 14, "k")
    v.box(5, 1, 10, 6, 1, 12, "Q"), v.box(11, 1, 10, 12, 1, 12, "Q"), v.box(7, 1, 9, 10, 1, 9, "Q")
    v.box(1, 6, 9, 1, 10, 13, "o"), v.box(16, 6, 9, 16, 10, 13, "o"), v.box(8, 7, 17, 9, 8, 19, "s"), v.box(7, 6, 20, 10, 9, 21, "r")
    v.box(4, 5, 0, 13, 11, 5, "s"), v.box(6, 4, 2, 11, 4, 4, "o")
    return v, 28


def pumpkin():
    v = vol(20, 20, 20)
    for i in range(-9, 9):
        for j in range(-9, 9):
            for k in range(14):
                d = max(abs(i + 0.5), abs(j + 0.5)) * 0.55 + math.hypot(i + 0.5, j + 0.5) * 0.45
                if d <= 8.6 - abs(k - 6.5) ** 2 * 0.055:
                    v.put(10 + i, 10 + j, k, "o" if (i + 18) % 4 and (j + 18) % 4 else "a")
    v.box(9, 9, 14, 10, 10, 17, "G"), v.put(8, 9, 14, "G"), v.put(11, 11, 14, "G")
    for x0 in (4, 12):
        for k in range(3):
            v.box(x0 + k // 2, 0, 7 + k, x0 + 3 - k // 2, 3, 7 + k, "L")
    v.box(4, 0, 3, 15, 3, 4, "L"), v.box(6, 0, 4, 7, 3, 4, "o"), v.box(11, 0, 4, 12, 3, 4, "o"), v.box(4, 0, 5, 4, 3, 5, "L"), v.box(15, 0, 5, 15, 3, 5, "L")
    v.v[:, :2, :] = np.where(v.v[:, 2:3, :] == 0, 0, v.v[:, :2, :])
    return v, 28


def island():
    v = vol(24, 24, 26)
    for i in range(-11, 12):
        for j in range(-11, 12):
            d = math.hypot(i, j) / 11 + (v.rng.random() - 0.5) * 0.14
            if d < 1:
                b = 12 - (1 - d) ** 0.75 * 12
                v.box(12 + i, 12 + j, b, 12 + i, 12 + j, 10, "s"), v.box(12 + i, 12 + j, max(b, 10), 12 + i, 12 + j, 12, "d"), v.put(12 + i, 12 + j, 13, "g")
    v.box(14, 14, 14, 15, 15, 18, "b"), v.ball(14.5, 14.5, 21, 4.4, "G", rough=0.6)
    v.box(6, 8, 14, 10, 12, 16, "p")
    for k in range(3):
        v.box(5, 7 + k, 17 + k, 11, 13 - k, 17 + k, "U")
    v.box(8, 8, 14, 8, 8, 15, "B")
    for k in range(9):
        v.box(17, 2, 13 - k, 18, 2, 13 - k, "c" if k % 3 else "i")
    return v, 40


def castle():
    v = vol(24, 24, 28)
    z = ground(v, 20, deep=4)
    v.box(5, 5, z, 18, 18, z + 7, "s")
    for x in range(5, 19, 2):
        v.put(x, 5, z + 8, "s"), v.put(18, x, z + 8, "s")
    for x, y, h, c in ((5, 5, 12, "u"), (17, 5, 12, "u"), (5, 17, 12, "u"), (17, 17, 12, "u"), (11, 11, 15, "r")):
        v.box(x - 2, y - 2, z, x + 2, y + 2, z + h, "e")
        for k in range(6):
            r = 3 - k * 0.55
            v.box(x - r, y - r, z + h + 1 + k, x + r, y + r, z + h + 1 + k, c)
        v.put(x, y - 2, z + h - 2, "L"), v.put(x + 2, y, z + h - 2, "L")
    v.box(10, 4, z, 12, 5, z + 4, "B")
    return v, 45


def lantern():
    v = vol(16, 16, 24)
    v.box(3, 3, 0, 12, 12, 1, "k"), v.box(4, 4, 2, 11, 11, 11, "Y")
    for x in (3, 12):
        for y in (3, 12):
            v.box(x, y, 0, x, y, 13, "k")
    v.box(7, 3, 2, 8, 3, 12, "k"), v.box(12, 7, 2, 12, 8, 12, "k")
    v.box(3, 3, 12, 12, 12, 13, "k"), v.box(5, 5, 14, 10, 10, 15, "k"), v.box(6, 7, 16, 6, 8, 19, "S"), v.box(9, 7, 16, 9, 8, 19, "S"), v.box(6, 7, 20, 9, 8, 20, "S")
    return v, 40


def bee():
    v = vol(24, 18, 20)
    v.box(4, 4, 3, 19, 13, 12, "y")
    for x in (8, 12, 16):
        v.box(x, 4, 3, x + 1, 13, 12, "k")
    v.box(3, 5, 4, 3, 12, 11, "y"), v.box(20, 7, 6, 21, 10, 8, "k")
    v.box(3, 4, 7, 3, 5, 10, "k"), v.box(3, 12, 7, 3, 13, 10, "k"), v.box(4, 3, 8, 5, 3, 10, "k"), v.put(4, 3, 10, "w")
    v.box(1, 5, 12, 3, 5, 13, "k"), v.box(1, 12, 12, 3, 12, 13, "k")
    v.box(8, 1, 13, 14, 6, 13, "i"), v.box(8, 11, 13, 14, 16, 13, "i"), v.box(9, 0, 14, 13, 4, 14, "i"), v.box(9, 13, 14, 13, 17, 14, "i")
    return v, -35


def train():
    v = vol(28, 16, 20)
    v.box(2, 3, 0, 25, 3, 0, "s"), v.box(2, 12, 0, 25, 12, 0, "s")
    for x in range(2, 26, 4):
        v.box(x, 2, 0, x + 1, 13, 0, "b")
    v.box(4, 4, 3, 24, 11, 4, "k"), v.box(5, 5, 5, 16, 10, 10, "u"), v.box(16, 4, 5, 24, 11, 14, "r"), v.box(15, 3, 15, 25, 12, 16, "k")
    v.box(18, 4, 9, 22, 4, 12, "L"), v.box(6, 6, 11, 8, 9, 14, "k"), v.box(5, 5, 15, 9, 10, 16, "y"), v.box(12, 6, 11, 13, 9, 12, "y")
    v.box(3, 6, 6, 4, 9, 9, "Y"), v.box(2, 4, 2, 3, 11, 4, "y")
    for x in (6, 12, 19):
        v.box(x, 3, 1, x + 3, 3, 4, "y"), v.box(x + 1, 2, 2, x + 2, 2, 3, "k")
    return v, 35


def cake():
    v = vol(20, 20, 20)
    v.box(2, 2, 0, 17, 17, 0, "e"), v.box(3, 3, 1, 16, 16, 9, "p"), v.box(3, 3, 5, 16, 16, 5, "m")
    v.box(3, 3, 9, 16, 16, 10, "w")
    for k in range(3, 17):
        for a in ((k, 3), (3, k), (16, k), (k, 16)):
            v.box(*a, 9 - v.rng.integers(0, 4), *a, 10, "w")
    for x, y in ((5, 5), (14, 5), (5, 14), (14, 14), (9, 4), (4, 9), (15, 10)):
        v.box(x, y, 11, x + 1, y + 1, 12, "r")
    v.box(9, 9, 11, 10, 10, 15, "c"), v.box(9, 9, 16, 10, 10, 17, "Y")
    return v, 45


def camp():
    v = vol(24, 24, 20)
    z = ground(v, 20, deep=3)
    for k in range(10):
        v.box(8, 6 + k * 0.62, z + k, 19, 6 + k * 0.62 + 1, z + k, "o"), v.box(8, 18 - k * 0.62, z + k, 19, 18 - k * 0.62 + 1, z + k, "a")
        v.box(9, 8 + k * 0.62, z + k, 9, 17 - k * 0.62, z + k, "k") if k < 8 else None
        v.box(8, 11.5 - (9 - k) * 0.35, z + k, 8, 12.6 + (9 - k) * 0.35, z + k, "n") if k > 5 else None
    v.box(3, 10, z, 6, 11, z, "B"), v.box(4, 9, z, 5, 12, z, "b"), v.box(4, 10, z + 1, 5, 11, z + 2, "O"), v.put(4, 10, z + 3, "Y"), v.put(5, 11, z + 3, "O"), v.put(4, 11, z + 4, "Y")
    v.box(18, 3, z, 19, 4, z, "s")
    return v, -30


MODELS = {
    "meadow": meadow, "petal": petal, "frost": frost, "dune": dune, "ember": ember, "tide": tide, "gem": gem, "geode": geode, "aurum": aurum, "void": void, "timber": timber,
    "stone": cube("s", "s", dots="c"), "grass": cube("g", "d", cap=True), "ore": cube("S", "S", dots="y"),
    "mushroom": mushroom, "slime": slime, "robot": robot, "pumpkin": pumpkin, "island": island, "castle": castle, "lantern": lantern, "bee": bee, "train": train, "cake": cake, "camp": camp,
}


def picture(name, folder, size=320):
    import bpy

    vx.fresh()
    v, turn = MODELS[name]() if name in MODELS else sprite(SPRITES[name])
    look = vx.Look("#dfe9ff", "#ffffff", sun=(-150, 48), sun_colour="#fff4e0", sun_power=3.4, haze=0, sky_power=0.95, grain=0.035)
    ob = vx.mesh_of(v, name, material=vx.material(look, haze=False))
    # Turn it around its middle, then let the camera frame exactly what is there.
    xyz = np.empty(len(ob.data.vertices) * 3)
    ob.data.vertices.foreach_get("co", xyz)
    xyz = xyz.reshape(-1, 3)
    lo, hi = xyz.min(0), xyz.max(0)
    ob.data.transform(__import__("mathutils").Matrix.Translation(tuple(-(lo + hi) / 2)))
    ob.rotation_euler = (0, 0, math.radians(turn))
    vx.world(look)
    vx.sun(look, 6)
    flat = name in SPRITES
    vx.camera((0, -100, 26 if flat else 58), (0, 0, 0), 85, ortho=30)
    cam = bpy.context.scene.camera
    bpy.context.view_layer.update()
    inv = np.array(cam.matrix_world.inverted())
    M = np.array(ob.matrix_world)
    p = np.c_[xyz - (lo + hi) / 2, np.ones(len(xyz))] @ M.T @ inv.T
    a, b = p[:, :2].min(0), p[:, :2].max(0)
    cam.data.ortho_scale = max(b - a) * 1.06
    mid = (a + b) / 2
    cam.location += cam.matrix_world.to_3x3() @ __import__("mathutils").Vector((mid[0], mid[1], 0))
    vx.render(os.path.join(os.path.abspath(folder), name + ".png"), size, size, samples=64, alpha=True, view="Standard")


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1 :]
    for n in args[1:] or [*MODELS, *SPRITES]:
        picture(n, args[0])
