"""Covers of instances: small block landscapes, all made here.

    blender -b --factory-startup -P art/covers.py -- <folder> [name ...] [--small]
"""
import math
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import voxel as vx  # noqa: E402

W, D, H = 300, 230, 110


def palette():
    p = vx.Palette()
    p.add("grass", "#6fae3f #67a53a #78b746 #82bd4c")
    p.add("lush", "#4f9a4a #46904a #5aa552")
    p.add("dry", "#b9a653 #c4b05c #ab9a4b")
    p.add("dirt", "#7a5638 #6f4e32 #845e3e")
    p.add("stone", "#8b8f96 #7f838b #979ba1 #75797f")
    p.add("slate", "#4c5160 #434857 #565c6b")
    p.add("moss", "#6b7f55 #5f7450 #788b60")
    p.add("snow", "#f4f8ff #eaf1fb #ffffff", soft=0.02)
    p.add("ice", "#a9d8f2 #bfe4f7 #93cbeb", soft=0.03)
    p.add("sand", "#e8d39a #dfc88c #f0dda8")
    p.add("red", "#c46a3c #b85f35 #cf7646")
    p.add("rust", "#9c4a2c #8f4227 #a85433")
    p.add("cream", "#e2b98a #d9ae7e #eac599")
    p.add("oakleaf", "#4d8f32 #438530 #5a9c3a #67a842")
    p.add("darkleaf", "#2f6a3a #285f35 #387642")
    p.add("pine", "#2f5f4a #285543 #386b54")
    p.add("birchleaf", "#93b74a #a2c455 #86aa42")
    p.add("pink", "#f4a6c4 #f8bcd3 #ee93b6 #ffd0e0")
    p.add("orange", "#e8862e #f09a3c #d97524 #f4ae4d")
    p.add("crimson", "#c8402f #d85238 #b53528")
    p.add("yellow", "#f2c23c #f7d056 #e6b22e")
    p.add("wood", "#6b4a2e #604229 #765335")
    p.add("darkwood", "#4a3224 #412b1f #543a2a")
    p.add("birch", "#e6e2d6 #d9d4c6 #3a3a38 #efece2")
    p.add("plank", "#b98a55 #ad7f4c #c49660")
    p.add("brick", "#a6a9b0 #989ba3 #b3b6bc")
    p.add("roof", "#7d3f3a #73382f #884842")
    p.add("blueroof", "#3f5f8a #375479 #486c9c")
    p.add("window", "#ffc266", glow=1.5)
    p.add("lantern", "#ffb04a", glow=2.2)
    p.add("lava", "#ff7a12 #ff8f24 #ff5a06", glow=0.95)
    p.add("ember", "#ffa030", glow=1.6)
    p.add("ash", "#332c30 #2b2529 #3c3439")
    p.add("ashlight", "#4d4246 #453a3f")
    p.add("violet", "#a86bff #bd8aff #8f52f0", glow=2.6)
    p.add("violetdim", "#5a3a8c #4f327d #66449b")
    p.add("cyan", "#4fe3ff #86efff #2ccdf0", glow=3.2)
    p.add("teal", "#2f8f8a #277f7c #3a9d97")
    p.add("cap", "#e2544e #d3463f #ee6a62", glow=0.25)
    p.add("capblue", "#3f8fff #5aa6ff #2f7cf0", glow=0.9)
    p.add("spot", "#fff3dc", glow=1.2)
    p.add("stem", "#efe4cf #e3d6bd")
    p.add("wheat", "#e9c75a #dcb84c #f3d670")
    p.add("cactus", "#4f8a45 #457d3d #5c9850")
    p.add("coral", "#ff7d92 #ffa06b #ffd166 #c78bff")
    p.add("white", "#ffffff #f3f6fb", soft=0.015)
    p.add("cloud", "#ffffff #f6f9ff", glow=0.12, soft=0.01)
    p.add("palm", "#5fae4a #54a043 #6dbb55")
    p.add("rail", "#c9b27a")
    return p


# ---- things that stand on the ground --------------------------------------------------------


def oak(v, x, y, leaf="oakleaf", wood="wood", big=1.0):
    r = v.rng
    z = v.top(x, y) + 1
    tall = int((4 + r.integers(0, 3)) * big)
    v.box(x, y, z, x + (big > 1.4), y + (big > 1.4), z + tall, wood)
    n = (2.6 + r.random() * 0.9) * big
    v.ball(x, y, z + tall + n * 0.35, n, leaf, squash=0.82, rough=1.1)
    for _ in range(2):
        v.ball(x + r.normal() * n * 0.5, y + r.normal() * n * 0.5, z + tall + n * 0.1, n * 0.66, leaf, squash=0.8, rough=1.0)


def pine(v, x, y, leaf="pine", snow=False, tall=None):
    r = v.rng
    z = v.top(x, y) + 1
    n = tall or int(9 + r.integers(0, 7))
    v.box(x, y, z, x, y, z + n - 1, "darkwood")
    for k in range(2, n + 2):
        rad = (n + 2 - k) / n * 3.6 * (1 if k % 2 else 0.66)
        for i in range(-4, 5):
            for j in range(-4, 5):
                if abs(i) + abs(j) * 0.9 <= rad + r.random() * 0.5:
                    v.put(x + i, y + j, z + k, leaf, over=False)
                    if snow and (k % 2) and r.random() < 0.8:
                        v.put(x + i, y + j, z + k + 1, "snow", over=False)


def birch(v, x, y, leaf="birchleaf"):
    r = v.rng
    z = v.top(x, y) + 1
    n = int(6 + r.integers(0, 4))
    v.box(x, y, z, x, y, z + n, "birch")
    v.ball(x, y, z + n, 2.5, leaf, squash=1.15, rough=0.9)


def palm(v, x, y):
    r = v.rng
    z, n, a = v.top(x, y) + 1, int(8 + r.integers(0, 4)), r.random() * 7
    px, py = x, y
    for k in range(n):
        px, py = x + math.cos(a) * (k / n) ** 2 * 3, y + math.sin(a) * (k / n) ** 2 * 3
        v.put(px, py, z + k, "wood")
    for i in range(8):
        b = i * math.tau / 8
        for s in range(1, 6):
            v.put(px + math.cos(b) * s, py + math.sin(b) * s, z + n + (1 if s < 3 else 0) - (s > 4), "palm")


def scatter(v, n, where, what, apart=4):
    done, tries = [], 0
    X, Y, _ = v.size
    while len(done) < n and tries < n * 60:
        tries += 1
        x, y = v.rng.integers(5, X - 6), v.rng.integers(5, Y - 6)
        if any(a <= x <= c and b <= y <= d for a, b, c, d in v.homes) and apart > 3:
            continue
        if where(x, y) and all((x - a) ** 2 + (y - b) ** 2 >= apart * apart for a, b in done):
            done.append((x, y))
            what(int(x), int(y))
    return done


def house(v, x, y, z, w=9, d=7, h=5, roof="roof", wall="plank"):
    v.homes.append((x - 5, y - 9, x + w + 5, y + d + 4))
    v.box(x - 1, y - 1, z + 1, x + w + 1, y + d + 9, z + 40, None)
    v.box(x, y, z - 6, x + w, y + d, z, "brick")
    v.box(x, y, z + 1, x + w, y + d, z + h, wall)
    for cx in (x, x + w):
        for cy in (y, y + d):
            v.box(cx, cy, z + 1, cx, cy, z + h, "darkwood")
    for i in range(d // 2 + 2):
        v.box(x - 1, y - 1 + i, z + h + i, x + w + 1, y + d + 1 - i, z + h + i, roof)
        v.box(x, y + i, z + h + i, x + w, y + d - i, z + h + i, wall) if i <= d // 2 else None
    for wx in range(x + 2, x + w - 1, 3):
        v.box(wx, y, z + 2, wx + 1, y, z + 3, "window")
        v.box(wx, y + d, z + 2, wx + 1, y + d, z + 3, "window")
    for wy in range(y + 2, y + d - 1, 3):
        v.box(x, wy, z + 2, x, wy + 1, z + 3, "window")
        v.box(x + w, wy, z + 2, x + w, wy + 1, z + 3, "window")


def tower(v, x, y, z, r=5, h=22, roof="blueroof", wall="brick"):
    for i in range(-r, r + 1):
        for j in range(-r, r + 1):
            if i * i + j * j <= r * r + 2:
                v.box(x + i, y + j, z - 12, x + i, y + j, z + h, wall)
    for k in range(r * 2 + 3):
        q = (r + 1.6) * (1 - k / (r * 2 + 3))
        for i in range(-r - 2, r + 3):
            for j in range(-r - 2, r + 3):
                if i * i + j * j <= q * q:
                    v.put(x + i, y + j, z + h + 1 + k, roof)
    for a in range(4):
        for k in range(z + 5, z + h - 2, 7):
            c, s = [(0, -r - 1), (r + 1, 0), (0, r + 1), (-r - 1, 0)][a]
            for e in range(2):
                for q in range(4):
                    px, py = x + (np.sign(c) * (abs(c) - q)), y + (np.sign(s) * (abs(s) - q))
                    if 0 <= px < v.size[0] and 0 <= py < v.size[1] and v.v[int(px), int(py), k + e]:
                        v.put(px, py, k + e, "window")
                        break


def clouds(pal, height=0, n=16, seed=3, size=(900, 700), name="cloud"):
    c = vx.Volume(size[0] // 6, size[1] // 6, 3, pal, seed)
    for _ in range(n):
        x, y = c.rng.integers(4, c.size[0] - 20), c.rng.integers(4, c.size[1] - 12)
        for _ in range(3):
            a, b, w, d = c.rng.integers(-5, 6), c.rng.integers(-3, 4), c.rng.integers(5, 15), c.rng.integers(3, 8)
            c.box(x + a, y + b, 0, x + a + w, y + b + d, 0, name)
            c.box(x + a + 2, y + b + 1, 1, x + a + w - 2, y + b + d - 1, 1, name)
    return c


# ---- stage ---------------------------------------------------------------------------------


def stage(v, look, water=None, water_colour="#2b7f9e", cloud=None, cloud_at=150, x=150, y=2, up=16, aim=(150, 150, 36), lens=27, z=None):
    """Look along +y from just above the ground at the near edge. What stands right before the camera goes away."""
    import bpy

    near = v.v[max(0, x - 26) : x + 27, : y + 20]
    ground = max(water or 0, *(int(np.nonzero(c)[0][-1]) if c.any() else 0 for c in v.v[max(0, x - 3) : x + 4, y].reshape(-1, H)))
    eye = z if z is not None else ground + up
    near[:, :, int(eye) - 5 :] = 0
    mat = vx.material(look)
    vx.mesh_of(v, "land", material=mat, open_sides=False)
    vx.bits_of(v, "bits", mat)
    if water is not None:
        bpy.ops.mesh.primitive_plane_add(size=6000, location=(W / 2, 3000 - 5, water + 0.82))
        bpy.context.object.data.materials.append(vx.material(look, "water", water=water_colour))
    if cloud is not None:
        o = vx.mesh_of(cloud, "clouds", material=mat)
        o.scale = (6, 6, 4)
        o.location = (W / 2 - cloud.size[0] * 3, 60, cloud_at)
    vx.world(look)
    vx.sun(look)
    vx.camera((x, y, eye), aim, lens)


def base(seed):
    return vx.Volume(W, D, H, palette(), seed)


def grid():
    return np.meshgrid(np.arange(W), np.arange(D), indexing="ij")


def flowers(v, n, where, names, clump=26, tuft="lush"):
    """Flowers grow in groups of one colour; tufts of grass grow everywhere."""
    field = vx.noise((W, D), clump, v.rng)
    kind = (vx.noise((W, D), clump * 1.7, v.rng) * len(names) * 0.999).astype(int)
    scatter(v, n, lambda x, y: where(x, y) and field[x, y] > 0.52, lambda x, y: v.bit(x, y, names[kind[x, y]], 0.34, 0.55, tuft), 1)
    if tuft:
        scatter(v, n, where, lambda x, y: v.bit(x, y, tuft, 0.22, 0.55), 1)


# ---- the pictures --------------------------------------------------------------------------


def meadow():
    v = base(11)
    X, Y = grid()
    river = 156 + 38 * np.sin(Y / 36.0 + 0.4) + (Y - 60) * 0.1
    off = np.abs(X - river)
    hills = vx.fbm((W, D), 70, v.rng) * 40 * vx.smooth(off, 14, 100) + vx.fbm((W, D), 22, v.rng) * 6
    peaks = vx.smooth(Y, 150, 215) * vx.fbm((W, D), 44, v.rng, 5) ** 1.5 * 118
    h = np.minimum(16 + hills + peaks - 6 * (1 - vx.smooth(off, 6, 15)), 106)
    rough = vx.noise((W, D), 5, v.rng) * 8
    top = np.where(h + rough > 72, v.pal["snow"], np.where(h + rough > 57, v.pal["stone"], np.where(off < 12, v.pal["sand"], v.pal["grass"])))
    v.land(h, (top, "dirt", "stone"))
    dry = lambda x, y: off[x, y] > 15 and h[x, y] < 52
    scatter(v, 130, lambda x, y: dry(x, y) and y > 34, lambda x, y: oak(v, x, y, "oakleaf" if v.rng.random() < 0.7 else "birchleaf"), 7)
    scatter(v, 12, lambda x, y: dry(x, y) and 14 < y < 60 and abs(x - 150) > 44, lambda x, y: oak(v, x, y, big=1.5), 13)
    flowers(v, 2600, lambda x, y: dry(x, y) and y < 90, ["yellow", "white", "crimson", "capblue"])
    look = vx.Look("#2f7fe0", "#bfe0fb", sun=(-96, 40), sun_colour="#ffe7c2", sun_power=5.4, glow="#ffe9c4", haze=0.0009, sky_power=1.05)
    stage(v, look, 14, "#1f86b8", clouds(v.pal, n=26), 150, aim=(150, 150, 38))


def sakura():
    v = base(23)
    X, Y = grid()
    lake = np.sqrt(((X - 158) / 1.45) ** 2 + (Y - 78) ** 2)
    peaks = vx.smooth(Y, 165, 215) * vx.fbm((W, D), 40, v.rng, 5) ** 1.4 * 105
    h = np.minimum(14 + vx.smooth(lake, 44, 120) * (6 + vx.fbm((W, D), 54, v.rng) * 28) + vx.fbm((W, D), 18, v.rng) * 5 - 6 * (1 - vx.smooth(lake, 38, 50)) + peaks, 106)
    rough = vx.noise((W, D), 5, v.rng) * 8
    top = np.where(h + rough > 74, v.pal["snow"], np.where(h + rough > 60, v.pal["slate"], np.where(lake < 48, v.pal["sand"], v.pal["lush"])))
    v.land(h, (top, "dirt", "stone"))
    scatter(v, 130, lambda x, y: lake[x, y] > 51 and y > 22 and h[x, y] < 56, lambda x, y: oak(v, x, y, "pink", "darkwood", 1.3 if v.rng.random() < 0.5 else 1.9), 11)
    fallen = vx.noise((W, D), 14, v.rng)
    scatter(v, 5200, lambda x, y: lake[x, y] > 46 and h[x, y] < 56 and fallen[x, y] > 0.4, lambda x, y: v.bit(x, y, "pink", 0.3, 0.06), 0)
    for i in range(-26, 27):
        z = 17 + int(round(6 * math.cos(i / 26 * math.pi / 2)))
        v.box(176 + i, 92, z, 176 + i, 97, z, "plank")
        for y in (92, 97):
            v.box(176 + i, y, z + 1, 176 + i, y, z + 1 + (i % 5 == 0), "crimson")
            if i % 13 == 0:
                v.box(176 + i, y, 4, 176 + i, y, z, "crimson")
    look = vx.Look("#5b9cec", "#ffdfe2", sun=(104, 34), sun_colour="#ffe6d0", sun_power=5.0, glow="#fff0dc", haze=0.0009)
    stage(v, look, 14, "#3d92c4", clouds(v.pal, n=18, seed=8), 150, up=15, aim=(156, 150, 31))


def alpine():
    v = base(31)
    X, Y = grid()
    peaks = vx.fbm((W, D), 58, v.rng, 5) ** 1.7 * 150 * vx.smooth(Y, 90, 200)
    side = vx.smooth(np.abs(X - 150), 40, 150) * 34
    h = np.minimum(18 + vx.fbm((W, D), 40, v.rng) * 12 + side * vx.smooth(Y, 20, 90) + peaks, 107)
    rough = vx.noise((W, D), 4, v.rng)
    steep = np.hypot(*np.gradient(vx.fbm((W, D), 14, v.rng) * 12 + h))
    v.land(h, (np.where((steep > 2.3) & (h > 44) & (rough > 0.35), v.pal["slate"], v.pal["snow"]), "stone", "slate"))
    z = v.top(180, 62)
    house(v, 176, 66, z, roof="snow", wall="wood")
    vx.lamp((181, 62, z + 4), "#ffb45a", 900, 1)
    scatter(v, 210, lambda x, y: h[x, y] < 58 and y > 22 and abs(x - 150) > 18 + (y < 60) * 20, lambda x, y: pine(v, x, y, snow=True), 6)
    scatter(v, 500, lambda x, y: y < 70, lambda x, y: v.bit(x, y, "snow", 0.4, 0.2), 1)
    look = vx.Look("#0c1c4a", "#6f8fd0", sun=(-60, 17), sun_colour="#ffc9a0", sun_power=3.0, glow="#ffb89a", haze=0.0013, stars=5, sky_power=1.0)
    stage(v, look, up=13, aim=(154, 150, 38))


def canyon():
    v = base(41)
    X, Y = grid()
    path = 160 + 22 * np.sin(Y / 40.0 + 0.9)
    off = np.abs(X - path)
    raw = vx.smooth(off + vx.fbm((W, D), 26, v.rng) * 34 - 14, 26, 78) * 58 + vx.fbm((W, D), 50, v.rng) * 14
    h = np.minimum(12 + np.round(raw / 9) * 9 * 0.8 + raw * 0.2 + vx.smooth(Y, 170, 229) * vx.fbm((W, D), 50, v.rng) * 40, 104)
    bands = [v.pal[n] for n in ("red", "cream", "rust", "red", "red", "cream", "rust", "rust", "red")]
    lift = (vx.noise((W, D), 60, v.rng) * 6)[:, :, None]
    zz = np.arange(H)[None, None, :]
    layer = np.array(bands)[((zz + lift) / 3.2).astype(int) % len(bands)]
    v.land(h, lambda depth, top: np.where((depth <= 1) & (top < 22), v.pal["sand"], layer))
    scatter(v, 46, lambda x, y: h[x, y] < 21 and y > 24, lambda x, y: (v.box(x, y, v.top(x, y) + 1, x, y, v.top(x, y) + 5, "cactus"), v.box(x - 2, y, v.top(x, y) - 1, x - 1, y, v.top(x, y) - 1, "cactus"), v.box(x - 2, y, v.top(x, y) - 1, x - 2, y, v.top(x, y) + 1, "cactus")), 10)
    scatter(v, 500, lambda x, y: h[x, y] < 21, lambda x, y: v.bit(x, y, "dry", 0.24, 0.5), 1)
    look = vx.Look("#4f86d8", "#ffc48c", sun=(84, 24), sun_colour="#ffcf98", sun_power=5.4, glow="#ffd9a0", haze=0.001)
    stage(v, look, cloud=clouds(v.pal, n=9, seed=5), cloud_at=160, x=162, up=12, aim=(150, 150, 38))


def ember():
    v = base(53)
    X, Y = grid()
    flow = 150 + 34 * np.sin(Y / 30.0 + 1) + 10 * np.sin(Y / 11.0)
    off = np.abs(X - flow)
    cone = np.sqrt((X - 196) ** 2 + (Y - 186) ** 2)
    h = 18 + vx.fbm((W, D), 44, v.rng) * 30 * vx.smooth(off, 6, 60) + vx.fbm((W, D), 10, v.rng) * 5 + np.maximum(0, 78 - cone * 1.05)
    h = np.where(cone < 12, 70, h)
    h = np.minimum(h, 106)
    crack = np.abs(vx.fbm((W, D), 24, v.rng) - 0.5)
    hot = (off < 7) | (cone < 12) | ((crack < 0.012) & (h < 60)) | ((np.abs((X - 196) + 5 * np.sin(Y / 6.0)) < 2.6) & (Y < 184) & (Y > 110) & (h > 30))
    h = np.where(off < 7, 15, h)
    top = np.where(hot, v.pal["lava"], np.where(vx.noise((W, D), 6, v.rng) > 0.6, v.pal["ashlight"], v.pal["ash"]))
    v.land(h, (top, "ash", "ash"))
    for x, y in scatter(v, 40, lambda x, y: off[x, y] > 14 and h[x, y] < 50 and y > 60, lambda x, y: None, 14):
        n = int(5 + v.rng.integers(0, 12))
        for k in range(n):
            r = (1 - k / n) * 2.4
            v.box(x - r, y - r, v.top(x, y) if k == 0 else z0 + k, x + r, y + r, (v.top(x, y) if k == 0 else z0 + k), "ash") if k else None
            z0 = v.top(x, y) if k == 0 else z0
    scatter(v, 700, lambda x, y: off[x, y] > 8, lambda x, y: v.bit(x, y, "ember", 0.12, 0.12), 1)
    look = vx.Look("#160a18", "#6a2018", sun=(20, 14), sun_colour="#ff8a5a", sun_power=0.7, glow="#d8602a", haze=0.0022, stars=3, sky_power=0.7)
    stage(v, look, up=13, aim=(158, 150, 40))


def crystal():
    v = base(61)
    X, Y = grid()
    r = np.sqrt((X - 150) ** 2 + ((Y - 40) / 2.2) ** 2)
    floor = 12 + vx.fbm((W, D), 26, v.rng) * 16 + vx.smooth(np.abs(X - 150), 46, 110) * 46
    roof = 92 - vx.fbm((W, D), 24, v.rng) * 26 - vx.smooth(np.abs(X - 150), 40, 105) * 34
    zz = np.arange(H)[None, None, :]
    solid = (zz <= floor[:, :, None]) | (zz >= roof[:, :, None])
    shade = vx.noise((W, D), 7, v.rng)[:, :, None] + zz * 0.004
    v.v = np.where(solid, np.where(shade > 0.62, v.pal["violetdim"], v.pal["slate"]), 0).astype(np.uint8)
    v.v[:, 200:, :] = np.where(solid[:, 200:, :] | True, v.pal["slate"], 0)
    for _ in range(64):
        x, y = v.rng.integers(60, 240), v.rng.integers(28, 196)
        col = np.nonzero(v.v[x, y] == 0)[0]
        if len(col) < 12:
            continue
        down = v.rng.random() < 0.35
        if y < 44 and abs(x - 150) < 24:
            continue
        z = col[-1] + 1 if down else col[0] - 1
        n, tilt, w = v.rng.integers(6, 22), v.rng.normal(0, 0.35, 2), 1 + v.rng.random() * 1.8
        name = "violet" if v.rng.random() < 0.72 else "cyan"
        for k in range(n):
            q = w * (1 - max(0, k - n * 0.6) / (n * 0.45))
            s = -k if down else k
            v.box(x + tilt[0] * k - q, y + tilt[1] * k - q, z + s, x + tilt[0] * k + q, y + tilt[1] * k + q, z + s, name)
    look = vx.Look("#120a26", "#2a1750", sun_power=0, haze=0.0042, sky_power=0.5, glow="#3a1f70")
    stage(v, look, 13, "#2a1c6a", z=36, aim=(150, 150, 40))
    vx.lamp((150, 60, 52), "#b58cff", 30000, 6)
    vx.lamp((110, 130, 50), "#6fd8ff", 34000, 6)
    vx.lamp((190, 160, 44), "#c79bff", 40000, 6)


def islands():
    v = base(71)
    spots = [(150, 112, 50, 44), (62, 96, 66, 26), (246, 130, 70, 30), (214, 62, 34, 17), (92, 176, 82, 24), (188, 200, 88, 22), (96, 46, 28, 14), (30, 170, 40, 20), (276, 200, 40, 22)]
    for cx, cy, cz, r in spots:
        wob = vx.fbm((W, D), 11, v.rng)
        bump = vx.fbm((W, D), 13, v.rng)
        for x in range(max(0, cx - r - 4), min(W, cx + r + 5)):
            for y in range(max(0, cy - r - 4), min(D, cy + r + 5)):
                d = math.hypot(x - cx, (y - cy) * 1.15) / r + (wob[x, y] - 0.5) * 0.7
                if d < 1:
                    t = cz + bump[x, y] * 9 * (1 - d) + 1
                    b = cz - (1 - d) ** 0.7 * r * 0.85 - wob[x, y] * 7
                    v.box(x, y, b, x, y, t - 3, "stone")
                    v.box(x, y, t - 3, x, y, t - 1, "dirt")
                    v.box(x, y, t, x, y, t, "grass")
        if cx == 150:
            house(v, 146, 96, v.top(150, 92), roof="blueroof")
        for _ in range(int(r * 0.7)):
            a, q = v.rng.random() * 7, v.rng.random() * r * 0.7
            x, y = int(cx + math.cos(a) * q), int(cy + math.sin(a) * q)
            if 6 < x < W - 6 and 6 < y < D - 6 and v.top(x, y) > 0 and v.v[x, y, v.top(x, y)] == v.pal["grass"] and not (138 < x < 164 and 84 < y < 110):
                oak(v, x, y, "oakleaf" if v.rng.random() < 0.75 else "pink")
    for x, y0, z in ((176, 76, 49), (70, 74, 66), (238, 104, 70)):
        for k in range(z):
            v.box(x, y0 - (k > 2), z - k, x + 2, y0 - (k > 2), z - k, "ice" if v.rng.random() < 0.8 else "white", over=False)
    ground = lambda x, y: v.top(x, y) > 0 and v.v[x, y, v.top(x, y)] == v.pal["grass"]
    flowers(v, 900, ground, ["yellow", "white", "pink"])
    look = vx.Look("#2c78e0", "#cfeaff", sun=(-100, 42), sun_colour="#ffe6c0", sun_power=5.2, glow="#fff2d8", haze=0.0012)
    stage(v, look, cloud=clouds(v.pal, n=46, seed=12), cloud_at=-20, x=150, y=1, z=66, aim=(150, 130, 52), lens=25)


def autumn():
    v = base(83)
    X, Y = grid()
    lake = np.sqrt(((X - 140) / 1.9) ** 2 + (Y - 74) ** 2)
    peaks = vx.smooth(Y, 150, 215) * vx.fbm((W, D), 48, v.rng, 5) ** 1.3 * 92
    h = np.minimum(13 + vx.smooth(lake, 40, 110) * (4 + vx.fbm((W, D), 46, v.rng) * 26) + vx.fbm((W, D), 14, v.rng) * 4 - 6 * (1 - vx.smooth(lake, 36, 46)) + peaks, 104)
    top = np.where(h > 66, v.pal["slate"], np.where(lake < 44, v.pal["dirt"], np.where(vx.noise((W, D), 9, v.rng) > 0.5, v.pal["dry"], v.pal["moss"])))
    v.land(h, (top, "dirt", "stone"))
    leaf = ["orange", "crimson", "yellow", "orange"]
    house(v, 206, 104, v.top(210, 102), roof="darkwood", wall="plank")
    scatter(v, 230, lambda x, y: lake[x, y] > 47 and y > 24 and h[x, y] < 64, lambda x, y: pine(v, x, y) if v.rng.random() < 0.18 else oak(v, x, y, leaf[v.rng.integers(0, 4)], "darkwood", 1.1 + v.rng.random() * 0.7), 7)
    scatter(v, 4200, lambda x, y: lake[x, y] > 43 and h[x, y] < 60, lambda x, y: v.bit(x, y, leaf[v.rng.integers(0, 4)], 0.3, 0.07), 0)
    look = vx.Look("#5f98dc", "#ffe6c4", sun=(-98, 28), sun_colour="#ffd9a4", sun_power=5.2, glow="#ffe7b8", haze=0.0009)
    stage(v, look, 13, "#3f7f9e", clouds(v.pal, n=14, seed=4), 160, up=14, aim=(150, 150, 32))


def lagoon():
    v = base(97)
    X, Y = grid()
    h = np.full((W, D), 4.0)
    for cx, cy, r, t in ((60, 96, 46, 15), (230, 120, 56, 20), (150, 190, 40, 12), (120, 60, 20, 4), (268, 52, 30, 8), (14, 180, 40, 16)):
        d = np.sqrt((X - cx) ** 2 + ((Y - cy) * 1.3) ** 2) + (vx.fbm((W, D), 16, v.rng) - 0.5) * 24
        h = np.maximum(h, 4 + vx.smooth(-d, -r * 1.7, -r) * 11 + np.maximum(0, 1 - d / r) ** 0.8 * t)
    h += vx.fbm((W, D), 12, v.rng) * 2.4 - 1
    top = np.where(h > 18.5, v.pal["lush"], v.pal["sand"])
    v.land(h, (top, "sand", "stone"))
    scatter(v, 90, lambda x, y: h[x, y] > 17 and y > 20, lambda x, y: palm(v, x, y), 7)
    scatter(v, 260, lambda x, y: 6 < h[x, y] < 12.5, lambda x, y: v.box(x, y, v.top(x, y) + 1, x, y, v.top(x, y) + 1 + v.rng.integers(0, 2), "coral"), 2)
    for i in range(22):
        v.box(206 - i, 84, 16, 206 - i, 86, 16, "plank")
        if i % 6 == 0:
            v.box(206 - i, 84, 5, 206 - i, 84, 16, "wood")
            v.box(206 - i, 86, 5, 206 - i, 86, 16, "wood")
    house(v, 208, 80, 16, w=8, d=7, h=4, roof="dry", wall="plank")
    look = vx.Look("#1f7fe8", "#c4efff", sun=(-44, 42), sun_colour="#fff0d0", sun_power=5.2, glow="#ffffff", haze=0.0013)
    stage(v, look, 14, "#0fb0c8", clouds(v.pal, n=22, seed=21), 170, up=20, aim=(150, 150, 14))


def village():
    v = base(103)
    X, Y = grid()
    shore = Y + 14 * np.sin(X / 38.0) - 52
    peaks = vx.smooth(Y, 160, 215) * vx.fbm((W, D), 46, v.rng, 5) ** 1.3 * 96
    h = np.minimum(9 + vx.smooth(shore, -6, 8) * 9 + vx.smooth(shore, 10, 110) * (8 + vx.fbm((W, D), 50, v.rng) * 18) + peaks + vx.fbm((W, D), 12, v.rng) * 2, 104)
    v.land(h, (np.where(shore < 6, v.pal["sand"], v.pal["lush"]), "dirt", "stone"))
    homes = [(92, 74, 10, 8), (128, 92, 11, 9), (170, 78, 9, 8), (206, 98, 12, 9), (60, 104, 9, 8), (150, 122, 10, 8), (236, 78, 9, 8), (104, 126, 9, 7), (196, 138, 10, 8), (30, 80, 9, 7), (262, 118, 9, 8)]
    for i, (x, y, w, d) in enumerate(homes):
        z = max(v.top(x, y), v.top(x + w, y), v.top(x, y + d), v.top(x + w, y + d))
        house(v, x, y, z, w, d, 5 + i % 3, roof=["roof", "blueroof", "darkwood"][i % 3], wall=["plank", "white", "plank"][i % 3])
    clear = lambda x, y: all(not (hx - 6 < x < hx + w + 6 and hy - 6 < y < hy + d + 6) for hx, hy, w, d in homes)
    scatter(v, 90, lambda x, y: shore[x, y] > 14 and clear(x, y) and h[x, y] < 60, lambda x, y: oak(v, x, y, "darkleaf") if v.rng.random() < 0.6 else pine(v, x, y), 8)
    for x, y in scatter(v, 34, lambda x, y: 6 < shore[x, y] < 80 and clear(x, y), lambda x, y: None, 10):
        z = v.top(x, y)
        if v.v[x, y, z] != v.pal["lush"] and v.v[x, y, z] != v.pal["sand"]:
            continue
        v.box(x, y, z + 1, x, y, z + 3, "darkwood")
        v.put(x, y, z + 4, "lantern")
        vx.lamp((x + 0.5, y - 0.8, z + 4.6), "#ffb45a", 1500, 0.5)
    for y in range(28, 60):
        v.box(148, y, 16, 151, y, 16, "plank")
        if y % 7 == 0:
            v.box(148, y, 3, 148, y, 18, "wood")
            v.box(151, y, 3, 151, y, 18, "wood")
            v.put(148, y, 19, "lantern")
            vx.lamp((148.5, y + 0.5, 20.6), "#ffb45a", 1500, 0.5)
    look = vx.Look("#081233", "#35508f", sun=(-30, 28), sun_colour="#8fb0ff", sun_power=1.5, glow="#6f86c8", haze=0.0014, stars=6, sky_power=1.0)
    stage(v, look, 13, "#0f3158", x=128, up=15, aim=(150, 150, 30))


def castle():
    v = base(109)
    X, Y = grid()
    hill = np.sqrt((X - 172) ** 2 + (Y - 126) ** 2)
    peaks = vx.smooth(Y, 170, 215) * vx.fbm((W, D), 44, v.rng, 5) ** 1.4 * 90
    h = np.minimum(13 + vx.fbm((W, D), 46, v.rng) * 14 + vx.smooth(-hill, -82, -22) * 34 + peaks + vx.fbm((W, D), 12, v.rng) * 3, 104)
    h = np.where(hill < 34, 50, h)
    rough = vx.noise((W, D), 6, v.rng) * 6
    v.land(h, (np.where((h + rough > 66), v.pal["slate"], np.where((hill > 36) & (hill < 56) & (rough > 3.6), v.pal["stone"], v.pal["grass"])), "dirt", "stone"))
    a = [(148, 104), (198, 104), (148, 150), (198, 150)]
    for (x0, y0), (x1, y1) in ((a[0], a[1]), (a[2], a[3]), (a[0], a[2]), (a[1], a[3])):
        v.box(x0, y0, 40, x1 + (x0 == x1), y1 + (y0 == y1), 61, "brick")
        for i in range(0, max(x1 - x0, y1 - y0), 3):
            v.put(x0 + (i if x1 > x0 else 0), y0 + (i if y1 > y0 else 0), 62, "brick")
    for x, y in a:
        tower(v, x, y, 51, 5, 20)
    v.box(160, 118, 50, 186, 140, 72, "brick")
    for x in range(160, 187, 2):
        v.put(x, 118, 73, "brick")
    for x in range(163, 185, 5):
        v.box(x, 118, 62, x + 1, 118, 65, "window")
        v.box(x, 118, 54, x + 1, 118, 57, "window")
    tower(v, 173, 130, 72, 6, 16, roof="roof")
    v.box(170, 103, 51, 176, 106, 58, "darkwood")
    for i in range(60):
        x, y = 173 - i * 0.7 + 10 * math.sin(i / 9), 103 - i * 1.5
        if y > 6:
            for q in range(-2, 3):
                v.put(x + q, y, v.top(x + q, y), "sand")
    scatter(v, 170, lambda x, y: hill[x, y] > 58 and y > 44 and h[x, y] < 60 and abs(x - (173 - (103 - y) * 0.47)) > 12, lambda x, y: pine(v, x, y, "darkleaf") if v.rng.random() < 0.4 else oak(v, x, y, "oakleaf"), 7)
    flowers(v, 1800, lambda x, y: y < 80 and v.v[x, y, v.top(x, y)] == v.pal["grass"], ["yellow", "white", "crimson"])
    look = vx.Look("#4a5fb4", "#ffb98a", sun=(-104, 20), sun_colour="#ffc48a", sun_power=5.2, glow="#ffd29a", haze=0.001)
    stage(v, look, cloud=clouds(v.pal, n=16, seed=6), cloud_at=165, x=140, up=20, aim=(156, 150, 63), lens=21)


def mushrooms():
    v = base(127)
    X, Y = grid()
    off = np.abs(X - 150 - 24 * np.sin(Y / 30.0))
    h = 14 + vx.smooth(off, 8, 90) * (6 + vx.fbm((W, D), 40, v.rng) * 26) + vx.fbm((W, D), 14, v.rng) * 5
    v.land(h, (np.where(vx.noise((W, D), 8, v.rng) > 0.5, v.pal["teal"], v.pal["darkleaf"]), "dirt", "slate"))

    def shroom(x, y, n, r, cap):
        z = v.top(x, y) + 1
        w = 1 if n > 16 else 0
        v.box(x - w, y - w, z - 1, x + w, y + w, z + n, "stem")
        for i in range(-r, r + 1):
            for j in range(-r, r + 1):
                d = math.hypot(i, j)
                if d <= r + 0.3:
                    k = int(round((1 - (d / (r + 0.5)) ** 2) ** 0.5 * r * 0.72))
                    v.box(x + i, y + j, z + n + (0 if d < r - 0.8 else -1), x + i, y + j, z + n + k, cap)
                    if v.rng.random() < 0.07:
                        v.put(x + i, y + j, z + n + k, "spot")
        vx.lamp((x + 0.5, y - r - 1.5, z + n - 2), "#7fc4ff" if cap == "capblue" else "#ffb08a", 130 * r, 1)

    for x, y in scatter(v, 40, lambda x, y: off[x, y] > 15 and y > 30 and (y > 90 or abs(x - 150) > 34), lambda x, y: None, 19):
        big = v.rng.random()
        shroom(x, y, int(10 + big * 26), int(5 + big * 7), "capblue" if v.rng.random() < 0.5 else "cap")
    for x, y in scatter(v, 90, lambda x, y: off[x, y] > 9, lambda x, y: None, 6):
        v.bit(x, y, "capblue" if v.rng.random() < 0.6 else "cap", 0.55, 1.1, "stem")
    scatter(v, 900, lambda x, y: off[x, y] > 7, lambda x, y: v.bit(x, y, "cyan", 0.1, 0.12), 1)
    look = vx.Look("#0a1430", "#1f4a63", sun=(-20, 40), sun_colour="#9fd0ff", sun_power=0.7, glow="#3f8fa8", haze=0.003, stars=3, sky_power=0.8)
    stage(v, look, 14, "#0f4a5e", up=12, aim=(150, 150, 34))


def aurora():
    v = base(131)
    X, Y = grid()
    h = np.full((W, D), 2.0)
    for _ in range(30):
        cx, cy, r = v.rng.integers(0, W), v.rng.integers(60, D), v.rng.integers(8, 26)
        if abs(cx - 150) < 26 and cy < 110:
            continue
        d = np.maximum(np.abs(X - cx) + (vx.noise((W, D), 7, v.rng) - 0.5) * 9, np.abs(Y - cy) * 1.2)
        h = np.maximum(h, np.where(d < r, 13 + (1 - d / r) ** 0.6 * r * (0.7 + v.rng.random() * 1.1) * (0.4 + cy / D), 0))
    floes = vx.noise((W, D), 13, v.rng)
    h = np.where((h < 5) & (floes > 0.66), 14, h)
    h = np.minimum(h + np.where(h > 14, vx.noise((W, D), 5, v.rng) * 5, 0), 104)
    v.land(h, ("snow", "ice", "ice"))
    look = vx.Look("#050d26", "#1d4f6e", sun=(-120, 30), sun_colour="#bcd8ff", sun_power=2.6, glow="#58c7b0", haze=0.0011, stars=7, sky_power=1.3)
    stage(v, look, 12, "#0a3a5a", up=11, aim=(150, 150, 36))
    import bpy

    # Curtains of light: thin sheets whose glow fades upwards.
    for i, (y0, z0, colour, amp) in enumerate(((330, 62, "#38f2a4", 60), (380, 84, "#5ad0ff", 80), (430, 100, "#b06bff", 70))):
        pts = [(-420 + k * 12, y0 + math.sin(k / 9 + i * 2) * amp + math.sin(k / 3.1) * 12) for k in range(96)]
        verts = [(x, y, z0) for x, y in pts] + [(x, y, z0 + 150) for x, y in pts]
        me = bpy.data.meshes.new("curtain")
        me.from_pydata(verts, [], [(k, k + 1, k + 97, k + 96) for k in range(95)])
        m = bpy.data.materials.new("curtain")
        N = vx.Nodes(m.node_tree)
        pos = N("ShaderNodeSeparateXYZ", {0: N("ShaderNodeNewGeometry").outputs["Position"]})
        t = N.math("DIVIDE", N.math("SUBTRACT", pos.outputs[2], float(z0)), 150.0)
        fade = N.math("MULTIPLY", N.math("POWER", N.math("SUBTRACT", 1.0, t, clamp=True), 2.2), N.math("MULTIPLY", t, 9.0, clamp=True))
        stripe = N("ShaderNodeTexNoise", {"Vector": N("ShaderNodeCombineXYZ", {0: pos.outputs[0]}).outputs[0], "Scale": 0.05, "Detail": 3.0}).outputs[0]
        fac = N.math("MULTIPLY", fade, N.math("MULTIPLY", stripe, 0.75))
        mix = N("ShaderNodeMixShader", {0: fac, 1: N("ShaderNodeBsdfTransparent").outputs[0], 2: N("ShaderNodeEmission", {"Color": (*vx.rgb(colour), 1), "Strength": 1.9}).outputs[0]})
        N.t.links.new(mix.outputs[0], N("ShaderNodeOutputMaterial").inputs[0])
        me.materials.append(m)
        bpy.context.collection.objects.link(bpy.data.objects.new("curtain", me))


def jungle():
    v = base(139)
    X, Y = grid()
    off = np.abs(X - 150 - 16 * np.sin(Y / 26.0))
    cliff = vx.smooth(Y + vx.fbm((W, D), 20, v.rng) * 22, 150, 156) * 40
    h = np.minimum(13 + vx.smooth(off, 9, 80) * (6 + vx.fbm((W, D), 34, v.rng) * 28) + cliff + vx.fbm((W, D), 12, v.rng) * 4 - 5 * (1 - vx.smooth(off, 6, 12)), 100)
    v.land(h, (np.where(vx.noise((W, D), 7, v.rng) > 0.3, v.pal["lush"], v.pal["moss"]), "dirt", "stone"))
    x0, y0, z0 = 190, 98, int(np.max(h[176:206, 84:112])) - 3
    for k in range(9):
        r = 19 - k * 2
        v.box(x0 - r, y0 - r, z0 - 14 if k == 0 else z0 + k * 3 - 2, x0 + r, y0 + r, z0 + k * 3, "stone" if k % 2 else "moss")
    v.box(x0 - 2, y0 - 20, z0, x0 + 2, y0, z0 + 22, "moss")
    v.box(x0 - 4, y0 - 5, z0 + 25, x0 + 4, y0 + 5, z0 + 31, "stone")
    v.box(x0 - 1, y0 - 6, z0 + 25, x0 + 1, y0 - 2, z0 + 29, "window")
    for x in range(140, 162):
        for k in range(12, 66):
            col = v.v[x, :, k]
            hit = np.nonzero(col)[0]
            if len(hit) and hit[0] > 120:
                v.put(x, hit[0] - 1, k, "ice" if v.rng.random() < 0.75 else "white")
    temple = lambda x, y: abs(x - x0) < 25 and abs(y - y0) < 26
    scatter(v, 150, lambda x, y: off[x, y] > 13 and y > 34 and not temple(x, y), lambda x, y: palm(v, x, y) if v.rng.random() < 0.22 and y > 70 else oak(v, x, y, "oakleaf" if v.rng.random() < 0.6 else "darkleaf", "wood", 1.1 + v.rng.random() * 0.9), 8)
    flowers(v, 2200, lambda x, y: off[x, y] > 10 and y < 100, ["crimson", "orange", "pink", "violet"])
    look = vx.Look("#4f9fd8", "#dff5e6", sun=(-96, 48), sun_colour="#fff0c4", sun_power=5.6, glow="#fff8dc", haze=0.0013)
    stage(v, look, 12, "#1f8f8a", clouds(v.pal, n=10, seed=2), 160, up=12, aim=(156, 150, 34))


def harvest():
    v = base(149)
    X, Y = grid()
    h = 14 + vx.fbm((W, D), 80, v.rng) * 22 + vx.smooth(Y, 150, 229) * vx.fbm((W, D), 50, v.rng) * 40
    field = (np.floor(X / 34 + np.floor(Y / 26) * 0.37).astype(int) * 7 + np.floor(Y / 26).astype(int) * 5) % 4
    lane = (np.mod(X + np.floor(Y / 26) * 12.6, 34) < 2) | (np.mod(Y, 26) < 2)
    crop = (field < 2) & ~lane & (h < 44)
    v.land(h, (np.where(lane, v.pal["sand"], np.where(crop, v.pal["dirt"], v.pal["grass"])), "dirt", "stone"))
    for x, y in np.argwhere(crop & (Y > 3)):
        v.bits.append((x + 0.1, y + 0.1, v.top(x, y) + 1, 0.8, 0.8 + v.rng.random() * 0.35, "wheat" if field[x, y] == 0 else ("yellow" if (x + y) % 2 else "birchleaf")))

    def mill(x, y, s=1.0, turn=0.4):
        z = v.top(x, y)
        n = int(20 * s)
        for k in range(-3, n):
            r = (5.4 - k / n * 2.2) * s
            for i in range(-7, 8):
                for j in range(-7, 8):
                    if i * i + j * j <= r * r:
                        v.put(x + i, y + j, z + k, "white" if k < n - 3 else "darkwood")
        for k in range(int(6 * s)):
            r = 4.4 * s * (1 - k / (6 * s))
            for i in range(-6, 7):
                for j in range(-6, 7):
                    if i * i + j * j <= r * r:
                        v.put(x + i, y + j, z + n + k, "roof")
        cz, cy = z + n - 1, y - int(5 * s)
        for a in range(4):
            b = turn + a * math.pi / 2
            for q in range(2, int(17 * s)):
                for w in range(0, 4 if q > 4 else 1):
                    v.put(x + math.cos(b) * q - math.sin(b) * w, cy, cz + math.sin(b) * q + math.cos(b) * w, "wood" if w == 0 else "cream")
        v.box(x - 1, cy, cz - 1, x + 1, y, cz + 1, "darkwood")
        v.box(x - 1, y - int(5 * s) - 0, z + 1, x + 1, y, z + 4, "darkwood")

    mill(206, 116, 1.2, 0.5)
    mill(84, 140, 1.0, 0.9)
    mill(250, 160, 0.95, 0.2)
    house(v, 226, 104, v.top(229, 100), roof="roof", wall="plank")
    scatter(v, 46, lambda x, y: field[x, y] > 1 and not lane[x, y] and y > 40 and abs(x - 206) > 24, lambda x, y: oak(v, x, y, "oakleaf"), 12)
    look = vx.Look("#3f86dc", "#ffe6bd", sun=(-92, 28), sun_colour="#ffdca4", sun_power=5.4, glow="#ffeec8", haze=0.001)
    stage(v, look, cloud=clouds(v.pal, n=26, seed=15), cloud_at=150, up=12, aim=(154, 150, 36))


def rift():
    v = base(157)
    for cx, cy, cz, r in ((150, 90, 34, 40), (54, 120, 50, 28), (250, 110, 46, 32), (120, 180, 66, 26), (212, 190, 60, 24), (20, 60, 24, 16), (282, 50, 26, 16)):
        wob, bump = vx.fbm((W, D), 12, v.rng), vx.fbm((W, D), 10, v.rng)
        for x in range(max(0, cx - r - 6), min(W, cx + r + 7)):
            for y in range(max(0, cy - r - 6), min(D, cy + r + 7)):
                d = math.hypot(x - cx, y - cy) / r + (wob[x, y] - 0.5) * 0.8
                if d < 1:
                    t = cz + bump[x, y] * 8 * (1 - d)
                    v.box(x, y, cz - (1 - d) ** 0.8 * r * 0.8 - wob[x, y] * 6, x, y, t, "slate")
                    if v.rng.random() < 0.985:
                        v.put(x, y, int(t), "violetdim" if bump[x, y] > 0.46 else "ash")
    for _ in range(40):
        x, y = v.rng.integers(8, W - 8), v.rng.integers(30, D - 8)
        z = v.top(x, y)
        if z < 0:
            continue
        n, w = v.rng.integers(5, 26), v.rng.integers(0, 3)
        name = "cyan" if v.rng.random() < 0.6 else "violet"
        for k in range(n):
            q = w * (1 - max(0, k - n * 0.55) / (n * 0.5))
            v.box(x - q, y - q, z + k, x + q, y + q, z + k, name)
    ring = 15
    for i in range(-ring - 3, ring + 4):
        for k in range(-ring - 3, ring + 4):
            d = math.hypot(i, k)
            if ring - 2.6 <= d <= ring + 1.2:
                v.box(158 + i, 104, 58 + k, 158 + i, 107, 58 + k, "ash" if (i * 7 + k * 3) % 9 else "cyan")
            elif d < ring - 2.6 and v.rng.random() < 0.9:
                v.put(158 + i, 106, 58 + k, "violet" if math.sin(d * 0.8 + math.atan2(k, i) * 3) > 0 else "violetdim")
    v.bits += [(v.rng.random() * W, 20 + v.rng.random() * 190, 20 + v.rng.random() * 80, 0.35, 0.35, "cyan") for _ in range(260)]
    look = vx.Look("#07041a", "#2b1454", sun=(-40, 34), sun_colour="#b9a2ff", sun_power=1.1, glow="#5a2fa8", haze=0.0021, stars=8, sky_power=0.6)
    stage(v, look, x=150, y=2, z=60, aim=(150, 130, 52), lens=26)
    vx.lamp((158, 92, 58), "#a07bff", 30000, 8)


SCENES = {f.__name__: f for f in (meadow, sakura, alpine, canyon, ember, crystal, islands, autumn, lagoon, village, castle, mushrooms, aurora, jungle, harvest, rift)}

if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1 :]
    small = "--small" in args
    args = [a for a in args if not a.startswith("--")]
    for name in args[1:] or SCENES:
        vx.fresh()
        SCENES[name]()
        vx.render(os.path.join(os.path.abspath(args[0]), name + ".png"), *((960, 400) if small else (1920, 800)), samples=48 if small else 160)
