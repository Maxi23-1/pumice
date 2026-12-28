"""Original pixel art for the demo: textures, resource packs, skins and screenshots. Nothing is taken from the game."""
import io, json, random, zipfile
from pathlib import Path
from PIL import Image, ImageDraw, ImageEnhance

COVERS = Path(__file__).resolve().parents[2] / "apps/desktop/public/art/covers"


def shade(rgb, f):
    return tuple(max(0, min(255, int(c * f))) for c in rgb) + (255,)


def noise(base, seed, spread=0.14, size=16):
    r, im = random.Random(seed), Image.new("RGBA", (size, size))
    for x in range(size):
        for y in range(size):
            im.putpixel((x, y), shade(base, 1 + r.uniform(-spread, spread)))
    return im


def block(name, palette, style):
    """One block texture. `style` 0 is rough, 1 is smooth with a border, 2 is bricks."""
    base = palette[name]
    im = noise(base, f"{name}{style}", (0.16, 0.05, 0.08)[style])
    d = ImageDraw.Draw(im)
    if style == 1:
        d.rectangle((0, 0, 15, 15), outline=shade(base, 0.72))
        d.line((1, 1, 14, 1), fill=shade(base, 1.25))
    if style == 2 or name.endswith("planks") or name == "cobblestone":
        for y in range(3, 16, 4):
            d.line((0, y, 15, y), fill=shade(base, 0.6))
            for x in range((y // 4 % 2) * 4 + 3, 16, 8):
                d.line((x, y - 3, x, y), fill=shade(base, 0.6))
    if name.endswith("_ore"):
        r = random.Random(name)
        vein = {"diamond_ore": (90, 220, 215), "iron_ore": (215, 165, 130), "gold_ore": (250, 210, 70)}[name]
        for _ in range(6):
            x, y = r.randrange(2, 13), r.randrange(2, 13)
            d.rectangle((x, y, x + 1, y + 1), fill=shade(vein, 1))
            d.point((x, y), fill=shade(vein, 1.3))
    if name == "grass_block_side":
        dirt = block("dirt", palette, style)
        r = random.Random(style)
        for x in range(16):
            for y in range(3 + r.randrange(3), 16):
                im.putpixel((x, y), dirt.getpixel((x, y)))
    return im


BLOCKS = {
    "stone": (128, 128, 132), "dirt": (134, 96, 67), "grass_block_top": (105, 160, 70), "grass_block_side": (105, 160, 70),
    "oak_planks": (174, 140, 86), "cobblestone": (120, 120, 122), "sand": (218, 206, 160), "diamond_ore": (128, 128, 132),
    "iron_ore": (128, 128, 132), "gold_ore": (128, 128, 132), "oak_log": (110, 86, 52), "spruce_planks": (116, 86, 52),
    "bricks": (156, 86, 70), "deepslate": (76, 76, 82), "snow": (236, 242, 248), "glowstone": (228, 190, 110),
}

# 16x16 item pictures: the first letter of each colour is used in the rows.
_TOOL = {"sword": [".......... ..oo.", "..........ohho.", ".........ohhho.", "........ohhho..", ".......ohhho...", "......ohhho....", "..oo.ohhho.....", "..osohhho......", "...oshho.......", "...osso........", "..obossso......", ".obbo.oo.......", "obbo...........", "obo............", ".o.............", "..............."],
         "pickaxe": ["................", "....ooooooo.....", "...ohhhhhhhoo...", "....ooooohhhho..", ".........obhho..", "........obbohho.", ".......obbo.oho.", "......obbo..oho.", ".....obbo...oho.", "....obbo.....o..", "...obbo.........", "..obbo..........", ".obbo...........", ".obo............", "..o.............", "................"],
         "axe": ["................", ".......oo.......", "......ohho......", ".....ohhhhoo....", "....ohhhhbbho...", "....ohhhobbo....", ".....oooobbo....", "........obbo....", ".......obbo.....", "......obbo......", ".....obbo.......", "....obbo........", "...obbo.........", "..obbo..........", "..obo...........", "...o............"]}
_ROUND = ["................", "........oo......", ".......ogo......", "....ooo.o.ooo...", "...ohhhooohhho..", "..ohhhhhhhhhhho.", "..ohwhhhhhhhhho.", "..ohwhhhhhhhhho.", "..ohhhhhhhhhhso.", "..ohhhhhhhhhhso.", "...ohhhhhhhhso..", "...ohhhhhhhsso..", "....osshhssso...", ".....oooooooo...", "................", "................"]
_LOAF = ["................", "................", "................", "................", ".........oooo...", ".......oohwhho..", ".....oohhhhhhho.", "...oohwhhhwhhho.", "..ohhhhhwhhhhso.", ".ohwhhhhhhhhsso.", ".ohhhhhhhhhsso..", "..osshhhhssso...", "...oosssssoo....", ".....ooooo......", "................", "................"]
_GEM = ["................", "................", ".....oooooo.....", "....ohwhhhso....", "...ohwhhhhsso...", "..ohwhhhhhhsso..", "..ohhhhhhhhsso..", "..ohhhhhhhssso..", "...ohhhhhssso...", "....ohhhssso....", ".....ohssso.....", "......osso......", ".......oo.......", "................", "................", "................"]
_ARMOUR = {
    "helmet": ["................", "................", "................", "....oooooooo....", "...ohwwhhhhso...", "..ohwhhhhhhsso..", "..ohhhhhhhhsso..", "..ohhooooohsso..", "..ohho....ohso..", "..oooo....oooo..", "................", "................", "................", "................", "................", "................"],
    "chestplate": ["................", "..ooo......ooo..", ".ohwhooooooshso.", ".ohhhhhhhhhhsso.", ".ooohwhhhhsooo..", "...ohwhhhhso....", "...ohhhhhhso....", "...ohhhhhhso....", "...ohhhhhsso....", "...ohhhhhsso....", "...osssssss.....", "....ooooooo.....", "................", "................", "................", "................"],
    "leggings": ["................", "...oooooooooo...", "...ohwhhhhhsso..", "...ohhhhhhhsso..", "...ohhhooohhso..", "...ohhso.ohhso..", "...ohhso.ohhso..", "...ohhso.ohhso..", "...ohhso.ohhso..", "...ohhso.ohhso..", "...ossso.ossso..", "...ooooo.ooooo..", "................", "................", "................", "................"],
    "boots": ["................", "................", "................", "................", "................", "................", "..ooooo..ooooo..", "..ohhso..ohhso..", "..ohhso..ohhso..", ".oohhso..ohhsoo.", ".ohhhso..ohhhso.", ".osssso..osssso.", ".oooooo..oooooo.", "................", "................", "................"],
}
DIAMOND, IRON, RED, BREAD, GOLD, GREEN = (84, 214, 208), (214, 218, 226), (214, 58, 52), (196, 140, 66), (248, 204, 62), (110, 172, 62)


def sprite(rows, main, extra=(128, 92, 52)):
    pal = {"o": (38, 30, 36, 255), "h": shade(main, 1), "s": shade(main, 0.68), "w": shade(main, 1.32), "b": shade(extra, 1), "g": shade(GREEN, 1)}
    im = Image.new("RGBA", (16, 16))
    for y, row in enumerate(rows[:16]):
        for x, c in enumerate(row.replace(" ", "")[:16]):
            if c in pal:
                im.putpixel((x, y), pal[c])
    return im


def items():
    out = {}
    for tier, colour in (("diamond", DIAMOND), ("iron", IRON), ("golden", GOLD)):
        for kind, rows in _TOOL.items():
            out[f"{tier}_{kind}"] = sprite(rows, colour)
        for kind, rows in _ARMOUR.items():
            out[f"{tier}_{kind}"] = sprite(rows, colour)
    out.update({
        "apple": sprite(_ROUND, RED), "golden_apple": sprite(_ROUND, GOLD), "bread": sprite(_LOAF, BREAD),
        "cooked_beef": sprite(_LOAF, (148, 82, 48)), "diamond": sprite(_GEM, DIAMOND), "emerald": sprite(_GEM, (60, 196, 96)),
        "iron_ingot": sprite(_LOAF, IRON), "gold_ingot": sprite(_LOAF, GOLD), "redstone": sprite(_GEM, RED),
        "ender_pearl": sprite(_ROUND, (46, 140, 120)), "coal": sprite(_GEM, (62, 62, 70)), "amethyst_shard": sprite(_GEM, (164, 112, 224)),
        "carrot": sprite(_LOAF, (238, 134, 40)), "wheat": sprite(_LOAF, (214, 182, 76)), "slime_ball": sprite(_ROUND, (120, 200, 100)),
        "shield": sprite(_ARMOUR["chestplate"], (150, 112, 68)), "torch": sprite(_TOOL["sword"], GOLD), "compass": sprite(_ROUND, IRON),
        "bow": sprite(_TOOL["axe"], (150, 112, 68)), "arrow": sprite(_TOOL["sword"], IRON), "map": sprite(_LOAF, (222, 204, 160)),
    })
    return out


def game_jar(path):
    """A stand-in for the game jar, so that item pictures show without anything of Mojang's."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w") as z:
        def put(name, im):
            b = io.BytesIO()
            im.save(b, "PNG")
            z.writestr(f"assets/minecraft/textures/{name}.png", b.getvalue())
        for n in BLOCKS:
            put(f"block/{n}", block(n, BLOCKS, 0))
        for n, im in items().items():
            put(f"item/{n}", im)

        # Shapes too, or the pictures come from the next game on this computer, which is a real one.
        def model(name, **m):
            z.writestr(f"assets/minecraft/models/{name}.json", json.dumps(m))
        for n in items():
            model(f"item/{n}", parent="builtin/generated", textures={"layer0": f"minecraft:item/{n}"})
        faces = {side: {"texture": "#all"} for side in ("down", "up", "north", "south", "west", "east")}
        for n in BLOCKS:
            model(f"item/{n}", textures={"all": f"minecraft:block/{n}"}, elements=[{"from": [0, 0, 0], "to": [16, 16, 16], "faces": faces}],
                  display={"gui": {"rotation": [30, 225, 0], "translation": [0, 0, 0], "scale": [0.625, 0.625, 0.625]}})


def resource_pack(path, title, style, tint, names, item_names=()):
    """A pack that changes `names`. Packs with the same texture names conflict."""
    pal = {n: tuple(min(255, int(c * t)) for c, t in zip(BLOCKS[n], tint)) for n in BLOCKS}
    made = items()
    with zipfile.ZipFile(path, "w") as z:
        def put(name, im):
            b = io.BytesIO()
            im.save(b, "PNG")
            z.writestr(name, b.getvalue())
        z.writestr("pack.mcmeta", json.dumps({"pack": {"pack_format": 34, "description": title}}))
        icon = block("grass_block_side", pal, style).resize((64, 64), Image.NEAREST)
        put("pack.png", icon)
        for n in names:
            put(f"assets/minecraft/textures/block/{n}.png", block(n, pal, style))
        for n in item_names:
            im = made[n]
            r, g, b, a = im.split()
            put(f"assets/minecraft/textures/item/{n}.png", Image.merge("RGBA", [c.point(lambda v, t=t: min(255, int(v * t))) for c, t in zip((r, g, b), tint)] + [a]))


def skin(path, seed, shirt, trousers, hair, skin_tone, eyes, hat=None, wear="belt", extra=(66, 48, 36)):
    """A 64x64 skin in the classic layout."""
    r = random.Random(seed)
    im = Image.new("RGBA", (64, 64))
    def fill(x, y, w, h, c, spread=0.06):
        for i in range(x, x + w):
            for j in range(y, y + h):
                im.putpixel((i, j), shade(c, 1 + r.uniform(-spread, spread)))
    # head: top, bottom, then the four sides
    fill(8, 0, 8, 8, hair); fill(16, 0, 8, 8, skin_tone); fill(0, 8, 32, 8, skin_tone)
    fill(0, 8, 32, 2, hair); fill(24, 8, 8, 8, hair); fill(0, 10, 4, 3, hair); fill(20, 10, 4, 3, hair)
    for x in (9, 13):
        fill(x, 12, 1, 1, (245, 245, 250), 0); fill(x + 1, 12, 1, 1, eyes, 0)
    fill(11, 14, 2, 1, tuple(int(c * 0.6) for c in skin_tone), 0)
    # body, right arm, right leg, left leg, left arm
    for x, y, w, sleeve in ((16, 16, 24, None), (40, 16, 16, skin_tone), (32, 48, 16, skin_tone)):
        fill(x + 4, y, w - 12 if w == 24 else 8, 4, shirt)
        fill(x, y + 4, w, 12, shirt)
        if sleeve:
            fill(x, y + 12, w, 4, sleeve)
    for x, y in ((0, 16), (16, 48)):
        fill(x + 4, y, 8, 4, trousers); fill(x, y + 4, 16, 12, trousers); fill(x, y + 13, 16, 3, (58, 46, 40))
    def band(y, h):  # all around the body
        fill(16, y, 24, h, extra)
    if wear == "belt":
        band(29, 2); fill(23, 29, 2, 2, (232, 192, 84), 0)
    elif wear == "stripes":
        for y in (21, 24, 27):
            band(y, 1)
    elif wear == "apron":
        fill(21, 23, 6, 9, extra); fill(21, 20, 1, 3, extra); fill(26, 20, 1, 3, extra); fill(22, 26, 4, 3, tuple(int(c * 0.85) for c in extra))
        fill(4, 20, 4, 5, extra); fill(20, 52, 4, 5, extra)
    elif wear == "scarf":
        band(20, 2); fill(25, 22, 2, 6, extra); fill(25, 28, 2, 1, tuple(int(c * 0.75) for c in extra))
    if hat:
        fill(40, 0, 8, 8, hat); fill(32, 8, 32, 3, hat); fill(32, 11, 32, 1, tuple(int(c * 0.7) for c in hat))
    im.save(path)


def screenshot(path, cover, seed, size=(1600, 900)):
    """A landscape of the app's own art, cut and lit a little differently each time."""
    r = random.Random(seed)
    im = Image.open(COVERS / f"{cover}.webp").convert("RGB")
    w, h = im.size
    ch = int(min(h, w * size[1] / size[0]) * r.uniform(0.72, 1.0))
    cw = int(ch * size[0] / size[1])
    x, y = r.randint(0, w - cw), r.randint((h - ch) // 2, h - ch)
    im = im.crop((x, y, x + cw, y + ch))
    if r.random() < 0.5:
        im = im.transpose(Image.FLIP_LEFT_RIGHT)
    im = ImageEnhance.Brightness(im).enhance(r.uniform(0.9, 1.08)).resize(size, Image.LANCZOS)
    im.save(path)
