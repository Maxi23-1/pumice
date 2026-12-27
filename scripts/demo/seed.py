"""Fill an empty data folder with a made-up player's Minecraft. Needs `serve` running on it (see make.py)."""
import json, os, random, shutil, sqlite3, time, uuid
from datetime import datetime, timedelta
from pathlib import Path

import art, nbt
from rpc import call, wait

HOUR, DAY = 3600_000, 86400_000
NOW = int(time.time() * 1000)

# name, loader, game version, icon, landscape, hours since last played, mods
INSTANCES = [
    ("Harvest Valley", "fabric", "1.21.1", "meadow", "harvest", 3,
     "fabric-api farmers-delight-refabricated sodium lithium modmenu ferrite-core entityculling appleskin jade"),
    ("Skyblock Odyssey", "fabric", "1.21.4", "island", "islands", 27, "fabric-api sodium lithium modmenu"),
    ("Create & Conquer", "neoforge", "1.21.1", "gear", "canyon", 52, ""),
    ("Cherry Grove", "fabric", "1.21.1", "petal", "sakura", 70, "fabric-api sodium lithium iris entityculling"),
    ("Shader Showcase", "fabric", "1.21.4", "moon", "aurora", 120, "sodium iris"),
    ("Old Favourites", "fabric", "1.20.1", "book", "autumn", 190, ""),
    ("Vanilla", None, "1.21.4", "grass", "alpine", 290, ""),
    ("Deep Delvers", "forge", "1.20.1", "pickaxe", "crystal", 410, ""),
    ("Redstone Lab", "fabric", "1.21.1", "bolt", "rift", 640, "fabric-api lithium"),
    ("Beta Days", None, "b1.7.3", "lantern", "lagoon", 900, ""),
]
# Mods that really do not get along, for the Compatibility tab (slug, version id).
OLD = [("sodium", None), ("iris", "URWeWMAt"), ("indium", "yTh7W27h"), ("sodium-extra", "mDbF0LZT"),
       ("reeses-sodium-options", "Rc9pkPug"), ("modmenu", "lEkperf6"), ("continuity", None)]
SERVERS = [("Hypixel", "mc.hypixel.net"), ("Wynncraft", "play.wynncraft.com"), ("CubeCraft", "play.cubecraft.net")]

home = Path()
ids = {}


def game(name):
    return home / "instances" / ids[name] / "minecraft"


def mods_of(slugs, instance, force=False):
    items = [{"provider": "modrinth", "projectId": s, "versionId": v, "kind": "mod"} for s, v in slugs]
    wait(call("content.install", instance=instance, items=items, dryRun=False, force=force, skipDependencies=force))


def instances():
    call("settings.update", patch={"onboarded": True, "language": "en", "ownsGame": True, "game": {"recordPerformance": True}})
    call("accounts.addOffline", name="Rowan", setActive=True)
    for name, loader, mc, icon, cover, ago, mods in INSTANCES:
        params = {"name": name, "mcVersion": mc}
        if loader:
            version = {"fabric": "0.20.1", "neoforge": "21.1.190", "forge": "47.4.0"}[loader]
            params["loader"] = {"kind": loader, "version": version}
        ids[name] = call("instances.createRecord", **params)["id"]
        if mods:
            mods_of([(s, None) for s in mods.split()], ids[name])
        print("instance", name)
    mods_of(OLD, ids["Old Favourites"], force=True)
    wait(call("game.install", instance=ids["Old Favourites"]))
    # Marked as installed: the pictures never start the game.
    for name, _, _, icon, cover, ago, _ in INSTANCES:
        f = home / "instances" / ids[name] / "instance.json"
        j = json.loads(f.read_text("utf8"))
        j.update(look={"icon": f"block:{icon}", "banner": f"art:{cover}"}, lastPlayed=NOW - ago * HOUR, state="ready")
        f.write_text(json.dumps(j), "utf8")
        game(name).mkdir(parents=True, exist_ok=True)
        options(name)
    call("instances.reload")
    art.game_jar(home / "meta/versions/1.21.1/1.21.1.jar")
    for name in ("Harvest Valley", "Skyblock Odyssey", "Cherry Grove"):
        for title, address in SERVERS:
            call("servers.add", instance=ids[name], server={"name": title, "address": address})


def options(name):
    keys = {"attack": "key.mouse.left", "use": "key.mouse.right", "forward": "key.keyboard.w", "left": "key.keyboard.a",
            "back": "key.keyboard.s", "right": "key.keyboard.d", "jump": "key.keyboard.space", "sneak": "key.keyboard.left.shift",
            "sprint": "key.keyboard.left.control", "inventory": "key.keyboard.e", "drop": "key.keyboard.q", "chat": "key.keyboard.t",
            "playerlist": "key.keyboard.tab", "pickItem": "key.mouse.middle", "swapOffhand": "key.keyboard.f"}
    lines = ["version:3955", "lang:en_us", "fov:0.25", "renderDistance:16", "simulationDistance:10", "guiScale:3", "gamma:0.8",
             "maxFps:165", "enableVsync:false", "graphicsMode:1", "mouseSensitivity:0.42", "invertYMouse:false", "autoJump:false",
             "soundCategory_master:0.7", "soundCategory_music:0.25", "soundCategory_ambient:0.8", "chatScale:1.0",
             "chatOpacity:0.9", "narrator:0", "skipMultiplayerWarning:true", "resourcePacks:[\"vanilla\"]"]
    (game(name) / "options.txt").write_text("\n".join(lines + [f"key_key.{k}:{v}" for k, v in keys.items()]) + "\n", "utf8")


# ---- worlds -------------------------------------------------------------------------------------

def item(slot, id, count=1, **components):
    d = {"Slot": nbt.Byte(slot), "id": id if ":" in id else f"minecraft:{id}", "count": count}
    if components:
        d["components"] = {f"minecraft:{k}": v for k, v in components.items()}
    return d


def player(seed, x, z):
    r = random.Random(seed)
    ench = lambda **e: {"enchantments": {"levels": {f"minecraft:{k}": v for k, v in e.items()}}}
    inv = [
        item(0, "diamond_sword", **ench(sharpness=4, looting=2, unbreaking=3)),
        item(1, "diamond_pickaxe", **ench(efficiency=5, fortune=3, mending=1)),
        item(2, "iron_axe", **ench(efficiency=3)), item(3, "bow", **ench(power=4)), item(4, "bread", 32),
        item(5, "golden_apple", 7), item(6, "torch", 64), item(7, "ender_pearl", 12), item(8, "compass"),
    ]
    stock = [("diamond", 23), ("emerald", 41), ("iron_ingot", 64), ("gold_ingot", 28), ("redstone", 64), ("coal", 57),
             ("amethyst_shard", 19), ("apple", 14), ("cooked_beef", 36), ("carrot", 48), ("wheat", 64), ("slime_ball", 9),
             ("arrow", 64), ("map", 3), ("iron_pickaxe", 1), ("golden_sword", 1), ("oak_planks", 64), ("cobblestone", 64),
             ("stone", 64), ("dirt", 33), ("glowstone", 21), ("spruce_planks", 40), ("oak_log", 52)]
    slots = sorted(r.sample(range(9, 36), len(stock)))
    inv += [item(s, i, n) for s, (i, n) in zip(slots, stock)]
    inv += [item(103, "diamond_helmet", **ench(protection=4)), item(102, "diamond_chestplate", **ench(protection=4, mending=1)),
            item(101, "iron_leggings"), item(100, "diamond_boots", **ench(feather_falling=4)), item(-106, "shield")]
    ender = [item(i, n, c) for i, (n, c) in enumerate([("diamond", 64), ("emerald", 64), ("golden_apple", 16), ("ender_pearl", 16),
                                                       ("diamond_boots", 1), ("gold_ingot", 64), ("amethyst_shard", 64)])]
    return {"DataVersion": 3955, "Inventory": inv, "EnderItems": ender, "Health": nbt.Float(18), "foodLevel": 17,
            "foodSaturationLevel": nbt.Float(5), "XpLevel": 34, "XpP": nbt.Float(0.42), "XpTotal": 2210,
            "Pos": [x + 0.5, 71.0, z + 0.5], "Dimension": "minecraft:overworld", "playerGameType": 0, "SelectedItemSlot": 0,
            "Rotation": [nbt.Float(90), nbt.Float(8)], "UUID": nbt.IntArray([r.randrange(-2**31, 2**31) for _ in range(4)])}


def packed(values, bits):
    per, out = 64 // bits, []
    for i in range(0, len(values), per):
        n = 0
        for k, v in enumerate(values[i:i + per]):
            n |= v << (k * bits)
        out.append(n - 2**64 if n >= 2**63 else n)
    return nbt.LongArray(out)


def chunk(cx, cz, r, extra):
    names = ["minecraft:air", "minecraft:grass_block", "minecraft:dirt", "minecraft:stone", "minecraft:water", "minecraft:sand"]
    names += [b for b, _ in extra]
    cells, heights = [0] * 4096, []
    for z in range(16):
        for x in range(16):
            wx, wz = cx * 16 + x, cz * 16 + z
            h = int(7 + 4 * __import__("math").sin(wx / 23) * __import__("math").cos(wz / 31) + 2 * __import__("math").sin((wx + wz) / 11))
            h = max(1, min(14, h))
            for y in range(h + 1):
                cells[y * 256 + z * 16 + x] = 3 if y < h - 2 else 2 if y < h else (5 if h <= 5 else 1)
            for y in range(h + 1, 6):
                cells[y * 256 + z * 16 + x] = 4
            heights.append(max(h, 5) + 1 + 64 + 64)
    for i, (_, count) in enumerate(extra):
        for _ in range(count):
            cells[r.randrange(12, 15) * 256 + r.randrange(256)] = 6 + i
    section = {"Y": nbt.Byte(4), "block_states": {"palette": [{"Name": n} for n in names], "data": packed(cells, 4)},
               "biomes": {"palette": ["minecraft:plains"]}}
    return {"DataVersion": 3955, "xPos": cx, "zPos": cz, "yPos": -4, "Status": "minecraft:full", "sections": [section],
            "Heightmaps": {"WORLD_SURFACE": packed(heights, 9)}, "block_entities": []}


def world(instance, name, seed, ago, modded=False, mode=0):
    r = random.Random(name)
    d = game(instance) / "saves" / name
    (d / "region").mkdir(parents=True, exist_ok=True)
    chunks = {}
    for cx in range(14):
        for cz in range(14):
            extra = []
            if modded and r.random() < 0.3:
                extra = [("farmersdelight:wild_cabbages", r.randrange(2, 9))]
                if r.random() < 0.4:
                    extra.append(("farmersdelight:cooking_pot", 1))
                    extra.append(("farmersdelight:cutting_board", 1))
            c = chunk(cx, cz, r, extra)
            if len(extra) > 1:
                c["block_entities"] = [{"id": "farmersdelight:cooking_pot", "x": cx * 16 + 3, "y": 77, "z": cz * 16 + 3,
                                        "Items": [item(0, "farmersdelight:tomato_sauce", 3), item(1, "farmersdelight:onion", 9)]}]
            chunks[(cx, cz)] = c
    nbt.region(d / "region/r.0.0.mca", chunks)
    p = player(name, 96, 112)
    if modded:
        p["Inventory"] = [i for i in p["Inventory"] if i["Slot"] not in (22, 23)]
        p["Inventory"] += [item(22, "farmersdelight:hamburger", 12), item(23, "farmersdelight:iron_knife")]
    level = {
        "LevelName": name, "DataVersion": 3955, "Version": {"Name": "1.21.1", "Id": 3955, "Snapshot": False, "Series": "main"},
        "version": 19133, "LastPlayed": nbt.Long(NOW - ago * HOUR), "GameType": mode, "Difficulty": nbt.Byte(2),
        "DifficultyLocked": False, "allowCommands": True, "hardcore": False, "initialized": True,
        "SpawnX": 96, "SpawnY": 71, "SpawnZ": 112, "SpawnAngle": nbt.Float(0),
        "Time": nbt.Long(2_410_000), "DayTime": nbt.Long(24000 * 93 + 1800), "raining": False, "thundering": False,
        "rainTime": 90000, "thunderTime": 120000, "clearWeatherTime": 0,
        "WorldGenSettings": {"seed": nbt.Long(seed), "generate_features": True, "bonus_chest": False, "dimensions": {}},
        "GameRules": {"keepInventory": "true", "doDaylightCycle": "true", "mobGriefing": "false", "doMobSpawning": "true",
                      "doWeatherCycle": "true", "randomTickSpeed": "3", "playersSleepingPercentage": "50",
                      "doFireTick": "true", "doInsomnia": "false", "announceAdvancements": "true"},
        "Player": p,
    }
    nbt.save(d / "level.dat", {"Data": level})
    friend = uuid.uuid5(uuid.NAMESPACE_DNS, "juniper")
    (d / "playerdata").mkdir(exist_ok=True)
    nbt.save(d / "playerdata" / f"{friend}.dat", player(name + "2", 40, 60))
    (game(instance) / "usercache.json").write_text(json.dumps([{"name": "Juniper", "uuid": str(friend), "expiresOn": "2030-01-01 00:00:00 +0000"}]), "utf8")
    from PIL import Image
    im = Image.open(art.COVERS / f"{r.choice(['meadow', 'harvest', 'lagoon', 'islands', 'village'])}-s.webp").convert("RGB")
    w, h = im.size
    im.crop(((w - h) // 2, 0, (w + h) // 2, h)).resize((64, 64)).save(d / "icon.png")


def worlds():
    world("Harvest Valley", "Willow Farm", -4172144997902289, 3, modded=True)
    world("Harvest Valley", "Old Harbor", 88120377451, 80, modded=True)
    world("Harvest Valley", "Cliffside Build", 5521, 400, mode=1)
    world("Skyblock Odyssey", "First Island", 1234567, 28)
    world("Vanilla", "Map study", 99, 300)
    world("Cherry Grove", "Petal Hills", 7777, 71)
    world("Shader Showcase", "Lake House", 42, 121)


# ---- pictures, skins, packs ----------------------------------------------------------------------

def screenshots():
    covers = sorted(p.stem for p in art.COVERS.glob("*.webp") if not p.stem.endswith("-s"))
    r = random.Random(5)
    names = ["Harvest Valley", "Skyblock Odyssey", "Cherry Grove", "Shader Showcase", "Vanilla"]
    day = datetime.now() - timedelta(hours=4)
    deck, n = [], 0
    for burst, count in enumerate((8, 8, 12, 8, 4)):
        name = names[burst % len(names)]
        d = game(name) / "screenshots"
        d.mkdir(parents=True, exist_ok=True)
        for k in range(count):
            if not deck:
                deck = r.sample(covers, len(covers))
            when = day - timedelta(minutes=k * r.randrange(3, 9))
            f = d / f"{when:%Y-%m-%d_%H.%M.%S}.png"
            art.screenshot(f, deck.pop(), n)
            os.utime(f, (when.timestamp(), when.timestamp()))
            n += 1
        day -= timedelta(days=r.choice([1, 2, 3]))


SKINS = [
    # name, shirt, trousers, hair, skin, eyes, hat, what is worn over the shirt, its colour
    ("Forest ranger", (58, 122, 70), (92, 68, 46), (120, 74, 38), (222, 172, 134), (60, 130, 80), (44, 92, 56), "belt", (84, 56, 36)),
    ("Tide diver", (38, 126, 168), (30, 58, 96), (32, 36, 52), (196, 142, 108), (40, 140, 200), None, "stripes", (232, 238, 244)),
    ("Ember walker", (172, 58, 44), (52, 40, 48), (236, 132, 48), (232, 188, 152), (170, 60, 40), None, "scarf", (246, 188, 66)),
    ("Village baker", (96, 136, 180), (112, 90, 70), (96, 60, 36), (224, 170, 130), (80, 100, 150), (244, 244, 240), "apron", (240, 236, 224)),
    ("Bee keeper", (236, 186, 46), (64, 56, 40), (60, 42, 26), (206, 152, 112), (70, 50, 30), (222, 196, 128), "stripes", (50, 42, 36)),
    ("Snow scout", (120, 170, 216), (62, 74, 110), (218, 200, 160), (236, 196, 166), (60, 90, 170), (232, 240, 250), "scarf", (214, 70, 74)),
    ("Night rider", (54, 52, 86), (32, 30, 46), (24, 22, 30), (186, 134, 100), (150, 90, 220), None, "belt", (132, 96, 206)),
    ("Gardener", (122, 168, 84), (76, 96, 130), (170, 84, 44), (230, 180, 142), (70, 120, 60), (196, 160, 96), "apron", (150, 104, 66)),
]


def skins():
    tmp = home / "tmp-art"
    tmp.mkdir(exist_ok=True)
    made = []
    for n, (name, *look) in enumerate(SKINS):
        art.skin(tmp / f"{n}.png", name, *look)
        made.append(call("skins.add", path=str(tmp / f"{n}.png"), name=name, variant="slim" if n % 2 else "classic"))
    where = [ids[n] for n in ("Harvest Valley", "Skyblock Odyssey", "Cherry Grove", "Vanilla")]
    wait(call("skins.apply", skin=made[2]["sha1"], instances=where))


def packs():
    d = game("Harvest Valley") / "resourcepacks"
    d.mkdir(parents=True, exist_ok=True)
    common = ["stone", "dirt", "grass_block_top", "grass_block_side", "oak_planks", "cobblestone", "sand"]
    specs = [
        ("Meadow Fresh", 1, (1.0, 1.14, 0.92), common + ["oak_log", "bricks", "snow"], ["apple", "bread", "diamond_sword"]),
        ("Cobalt Nights", 0, (0.72, 0.86, 1.35), common + ["diamond_ore", "iron_ore", "deepslate"], ["diamond_sword", "diamond_pickaxe", "apple"]),
        ("Candy Blocks", 2, (1.35, 0.82, 1.08), common + ["gold_ore", "glowstone", "spruce_planks"], ["bread", "golden_apple"]),
    ]
    files = []
    for title, style, tint, blocks, things in specs:
        f = d / f"{title}.zip"
        art.resource_pack(f, title, style, tint, blocks, things)
        files.append(str(f))
    call("respack.create", name="My favourite mix", target={"instance": ids["Harvest Valley"]}, sources=files)


# ---- history of play -----------------------------------------------------------------------------

def sessions():
    """A year of play: rows in the session tables, as the game watcher would have written them."""
    call("stats.overview")  # creates the tables
    r = random.Random(11)
    weights = {"Harvest Valley": 40, "Skyblock Odyssey": 18, "Create & Conquer": 14, "Cherry Grove": 9, "Shader Showcase": 5,
               "Vanilla": 8, "Deep Delvers": 4}
    places = {"Harvest Valley": [("world", "Willow Farm"), ("world", "Old Harbor"), ("server", "play.wynncraft.com")],
              "Skyblock Odyssey": [("world", "First Island"), ("server", "mc.hypixel.net")],
              "Vanilla": [("world", "Map study"), ("server", "play.cubecraft.net")],
              "Cherry Grove": [("world", "Petal Hills")], "Shader Showcase": [("world", "Lake House")]}
    mods = {n: [{"path": f"mods/{e['path'].split('/')[-1]}", "name": e["name"], "version": e["version"], "mark": e.get("sha1", "")}
                for e in json.loads((home / "instances" / ids[n] / "content.json").read_text("utf8"))["entries"]]
            if (home / "instances" / ids[n] / "content.json").exists() else [] for n in weights}
    db = sqlite3.connect(home / "pumice.db", timeout=30)
    total, last = {}, {}
    now = datetime.now()
    changed = now - timedelta(days=38)  # Harvest Valley starts more slowly since then
    day = datetime(now.year, 1, 2)
    old_hash = [m for m in mods["Harvest Valley"] if m["name"] != "Jade 🔍"][:-2]
    for h, items in [("demo-before", old_hash), ("demo-after", mods["Harvest Valley"])] + [(f"demo-{ids[n]}", mods[n]) for n in weights]:
        db.execute("INSERT OR REPLACE INTO insight_content(hash, items) VALUES(?, ?)", (h, json.dumps(items)))
    info = {i[0]: i for i in INSTANCES}

    def add(name, start, mins, place=None):
        ms, length = int(start.timestamp() * 1000), mins * 60_000
        new = name != "Harvest Valley" or start >= changed
        slow = name == "Harvest Valley" and new
        startup = int(r.gauss(21800 if slow else 14100, 700))
        content = f"demo-{ids[name]}" if name != "Harvest Valley" else ("demo-after" if new else "demo-before")
        s = str(uuid.uuid4())
        fps = r.gauss(142 if name != "Shader Showcase" else 71, 6)
        db.execute(
            "INSERT INTO insight_sessions(session, instance, started_at, spawned_at, ready_at, ended_at, last_beat, active_ms, exit_code, counted,"
            " rss_peak, rss_avg, heap_peak, heap_avg, heap_max, cpu_avg, cpu_peak, fps_avg, fps_low, gc_p99_ms, gc_max_ms, gc_total_ms, live_set,"
            " mod_count, content_hash, jvm_preset, mc_version, loader) VALUES(" + ",".join("?" * 28) + ")",
            (s, ids[name], ms, ms + 400, ms + 400 + startup, ms + length, ms + length, length, 0, 1,
             int(r.gauss(4.1, .2) * 2**30), int(r.gauss(3.4, .2) * 2**30), int(2.9 * 2**30), int(2.1 * 2**30), 4 * 2**30, r.gauss(31, 4), r.gauss(78, 6),
             fps, fps * .62, r.gauss(11, 2), r.gauss(34, 6), r.gauss(2100, 300), int(1.3 * 2**30),
             len(mods[name]), content, "auto", info[name][2], info[name][1] or ""))
        if place:
            db.execute("INSERT INTO insight_visits(session, kind, name, started_at, ended_at) VALUES(?,?,?,?,?)",
                       (s, place[0], place[1], ms + startup + 5000, ms + length - 3000))
        total[name] = total.get(name, 0) + mins * 60
        last[name] = max(last.get(name, 0), ms)

    while day < now - timedelta(days=2):
        busy = 0.8 if day.weekday() >= 4 else 0.5
        if day.month == 7:
            busy = 0.9
        if r.random() < busy:
            for k in range(2 if r.random() < 0.18 else 1):
                name = r.choices(list(weights), list(weights.values()))[0]
                hour = r.choice([16, 17, 18, 19, 20, 20, 21, 21, 22]) - 5 * k
                mins = int(r.triangular(20, 230, 70 if day.weekday() < 5 else 130))
                add(name, day.replace(hour=hour, minute=r.randrange(60)), mins, r.choice(places.get(name, [None])))
        day += timedelta(days=1)
    # The last days, so that "Jump back in" and "This week" have something to show.
    for name, _, _, _, _, ago, _ in INSTANCES:
        if name in places:
            for n, place in enumerate(places[name]):
                add(name, now - timedelta(hours=ago + 2 + n * 29), r.randrange(40, 150), place)
    db.commit()
    db.close()
    for name in ids:
        f = home / "instances" / ids[name] / "instance.json"
        j = json.loads(f.read_text("utf8"))
        if name in total:
            j["playTimeSecs"] = total[name]
        j["lastPlayed"] = NOW - info[name][5] * HOUR
        f.write_text(json.dumps(j), "utf8")
    call("instances.reload")


# ---- what a few pictures need --------------------------------------------------------------------

def timeline():
    """Some weeks of changes to Harvest Valley, then dated back over those weeks."""
    i, g = ids["Harvest Valley"], game("Harvest Valley")
    (g / "config").mkdir(exist_ok=True)

    def config(name, **values):
        (g / "config" / name).write_text(json.dumps(values, indent=2) + "\n", "utf8")

    def point(label=None):
        wait(call("timeline.snapshot", instance=i, label=label, pinned=bool(label)))

    def set_option(key, value):
        f = g / "options.txt"
        f.write_text("\n".join(f"{key}:{value}" if l.startswith(key + ":") else l for l in f.read_text("utf8").splitlines()) + "\n", "utf8")

    point("A calm start")
    config("farmersdelight-common.json", cabbageSpawnChance=30, richSoilBoost=0.2)
    config("sodium-options.json", quality="fancy", smoothLighting=True)
    point()
    set_option("renderDistance", 24)
    set_option("fov", 0.4)
    point()
    mods_of([("iris", None)], i)
    point("Looks great, 140 FPS")
    jade = [e["entry"]["path"] for e in call("content.list", instance=i) if "jade" in e["entry"]["path"].lower()]
    call("content.toggle", instance=i, paths=jade, enabled=False)
    point()
    call("content.toggle", instance=i, paths=jade, enabled=True)
    config("farmersdelight-common.json", cabbageSpawnChance=45, richSoilBoost=0.35)
    config("appleskin.json", showFoodValues=True, showSaturation=True)
    point("Before the big update")
    mods_of([("xaeros-minimap", None), ("mouse-tweaks", None)], i)
    set_option("renderDistance", 18)
    config("sodium-options.json", quality="fancy", smoothLighting=True, chunkBuilderThreads=6)
    point()
    snaps = sorted((home / "instances" / i / "timeline/snapshots").glob("*.json"), key=lambda f: json.loads(f.read_text("utf8"))["at"])
    r = random.Random(3)
    at = NOW - 4 * HOUR
    for k, f in enumerate(reversed(snaps)):
        j = json.loads(f.read_text("utf8"))
        j["at"] = at
        if k % 5 != 3:
            j["outcomes"] = [{"session": str(uuid.uuid4()), "at": at + HOUR, "result": "crashed" if k == 3 else "worked",
                              "startupMs": int(r.gauss(16000, 900)), "playSecs": r.randrange(900, 9000), "fpsAvg": r.gauss(138, 8)}]
        f.write_text(json.dumps(j), "utf8")
        at -= int(r.uniform(9, 52) * HOUR)


def crash():
    """A crash of Cherry Grove, written the way the game writes it. Pumice explains it by itself."""
    g = game("Cherry Grove")
    (g / "crash-reports").mkdir(exist_ok=True)
    (g / "logs").mkdir(exist_ok=True)
    when = datetime.now() - timedelta(hours=1)
    trace = """java.lang.RuntimeException: Could not execute entrypoint stage 'client' due to errors, provided by 'entityculling' at 'dev.tr7zw.entityculling.EntityCullingMod'!
\tat net.fabricmc.loader.impl.FabricLoaderImpl.lambda$invokeEntrypoints$2(FabricLoaderImpl.java:409)
\tat net.fabricmc.loader.impl.util.ExceptionUtil.gatherExceptions(ExceptionUtil.java:33)
\tat net.fabricmc.loader.impl.FabricLoaderImpl.invokeEntrypoints(FabricLoaderImpl.java:397)
\tat net.minecraft.class_310.<init>(class_310.java:459)
\tat net.minecraft.client.main.Main.main(Main.java:223)
Caused by: java.lang.NoSuchMethodError: 'void dev.tr7zw.entityculling.EntityCullingModBase.onInitialize()'
\tat dev.tr7zw.entityculling.EntityCullingMod.onInitializeClient(EntityCullingMod.java:17)
\tat net.fabricmc.loader.impl.FabricLoaderImpl.invokeEntrypoints(FabricLoaderImpl.java:392)
\t... 2 more
"""
    report = f"""---- Minecraft Crash Report ----
// Why did you do that?

Time: {when:%Y-%m-%d %H:%M:%S}
Description: Initializing game

{trace}

A detailed walkthrough of the error, its code path and all known details is as follows:
---------------------------------------------------------------------------------------

-- System Details --
Details:
\tMinecraft Version: 1.21.1
\tOperating System: Windows 11 (amd64) version 10.0
\tJava Version: 21.0.4, Microsoft
\tFabric Mods:
\t\tentityculling: EntityCulling 1.8.0
\t\tfabric-api: Fabric API 0.116.0+1.21.1
\t\tiris: Iris 1.8.8+mc1.21.1
\t\tlithium: Lithium 0.15.0+mc1.21.1
\t\tsodium: Sodium 0.6.13+mc1.21.1
"""
    name = f"crash-{when:%Y-%m-%d_%H.%M.%S}-client.txt"
    (g / "crash-reports" / name).write_text(report, "utf8")
    log = f"[{when:%H:%M:%S}] [main/INFO]: Loading Minecraft 1.21.1 with Fabric Loader 0.20.1\n[{when:%H:%M:%S}] [Render thread/ERROR]: Unreported exception thrown!\n{trace}"
    (g / "logs/latest.log").write_text(log, "utf8")
    ms = int(when.timestamp() * 1000)
    db = sqlite3.connect(home / "pumice.db", timeout=30)
    db.execute("INSERT INTO insight_sessions(session, instance, started_at, spawned_at, ended_at, last_beat, active_ms, exit_code, crashed, counted,"
               " crash_report, content_hash, mc_version, loader) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               (str(uuid.uuid4()), ids["Cherry Grove"], ms - 20000, ms - 19600, ms, ms, 19000, -1, 1, 1,
                f"crash-reports/{name}", "demo-crash", "1.21.1", "fabric"))
    db.commit()
    db.close()


def lab():
    """An experiment with the numbers of its runs. The app works out the result from them."""
    i = ids["Harvest Valley"]
    memory = lambda gb: [{"type": "memory", "memory": {"mode": "fixed", "min_mb": 1024, "max_mb": gb * 1024}}]
    e = call("lab.create", instance=i, name="Memory", world="Willow Farm", repetitions=5, durationSecs=60, warmupSecs=30,
             variants=[{"id": "", "name": f"{gb} GB", "patches": memory(gb)} for gb in (2, 4, 6)])
    f = home / "lab" / f"{e.get('id') or e['experiment']['id']}.json"
    j = json.loads(f.read_text("utf8"))
    r = random.Random(8)
    base = {"2 GB": (108, 52, 17900, 24.0, 61, 3.9, 3050), "4 GB": (131, 84, 15100, 19.5, 24, 1.3, 4820), "6 GB": (133, 87, 15000, 19.2, 22, 1.1, 6100)}
    start = NOW - 3 * DAY
    j["runs"] = []
    for n in range(5):
        for v in j["variants"]:
            metrics = {k: round(x * r.uniform(0.965, 1.035), 2) for k, x in
                       zip(("fps", "fps_low", "startup", "tick", "gc_pause", "gc_time", "memory"), base[v["name"]])}
            start += 3 * 60_000
            j["runs"].append({"variant": v["id"], "round": n + 1, "session": str(uuid.uuid4()), "at": start, "state": "done", "problem": None, "metrics": metrics})
    j["createdAt"], j["finishedAt"] = NOW - 3 * DAY, start
    f.write_text(json.dumps(j), "utf8")


def sync():
    items = [{"type": "options", "categories": ["keybinds", "mouse", "video", "sound", "chat", "accessibility", "language"], "keys": [], "except": []},
             {"type": "servers"}]
    g = call("sync.create", name="My settings", mode="live", members=[ids[n] for n in ids], everyone=True, source=ids["Harvest Valley"], items=items)
    wait(call("sync.apply", group=g.get("id") or g["group"]["id"]))


STEPS = [instances, worlds, screenshots, skins, packs, sessions, sync, timeline, lab, crash]


def seed(data_folder, only=()):
    global home
    home = Path(data_folder)
    if only or (home / "demo-ids.json").exists():
        ids.update(json.loads((home / "demo-ids.json").read_text("utf8")))
    for step in STEPS:
        if not only or step.__name__ in only:
            print("==", step.__name__, flush=True)
            step()
            (home / "demo-ids.json").write_text(json.dumps(ids), "utf8")


if __name__ == "__main__":
    import sys
    seed(sys.argv[1], sys.argv[2:])
