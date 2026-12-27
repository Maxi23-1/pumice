"""Small voxel toolkit for Blender: paint blocks into a numpy volume, turn what is visible into one mesh,
light it and render it. All the artwork of Pumice (covers and instance icons) is made with it, from
nothing: no textures, models or shapes of any game are used."""
import math
import bpy
import numpy as np


def rgb(h):
    """'#rrggbb' to linear light, which is what the renderer works in."""
    c = [int(h[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


class Palette:
    """Names to small numbers. A colour can have several shades, picked at random per block."""

    def __init__(self):
        self.ids, self.rows = {}, [None]

    def add(self, name, shades, glow=0.0, soft=0.05):
        self.ids[name] = len(self.rows)
        self.rows.append(([rgb(s) for s in shades.split()], glow, soft))

    def __getitem__(self, name):
        return self.ids[name]


# ---- shapes of land ------------------------------------------------------------------------


def noise(shape, scale, rng):
    """Smooth value noise between 0 and 1."""
    w, h = shape
    gx, gy = int(w / scale) + 3, int(h / scale) + 3
    g = rng.random((gx, gy))
    x, y = np.arange(w) / scale, np.arange(h) / scale
    xi, yi = x.astype(int), y.astype(int)
    fx, fy = x - xi, y - yi
    fx, fy = (fx * fx * (3 - 2 * fx))[:, None], (fy * fy * (3 - 2 * fy))[None, :]
    a, b = g[np.ix_(xi, yi)], g[np.ix_(xi + 1, yi)]
    c, d = g[np.ix_(xi, yi + 1)], g[np.ix_(xi + 1, yi + 1)]
    return (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy


def fbm(shape, scale, rng, octaves=4, gain=0.5):
    out, amp, total = np.zeros(shape), 1.0, 0.0
    for _ in range(octaves):
        out += noise(shape, max(scale, 2), rng) * amp
        total += amp
        scale /= 2.03
        amp *= gain
    return out / total


def smooth(x, a, b):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


class Volume:
    def __init__(self, x, y, z, pal, seed=1):
        self.v = np.zeros((x, y, z), np.uint8)
        self.pal, self.rng = pal, np.random.default_rng(seed)
        self.bits, self.homes = [], []

    @property
    def size(self):
        return self.v.shape

    def put(self, x, y, z, name, over=True):
        x, y, z = int(round(x)), int(round(y)), int(round(z))
        if all(0 <= c < s for c, s in zip((x, y, z), self.v.shape)) and (over or not self.v[x, y, z]):
            self.v[x, y, z] = self.pal[name]

    def box(self, x0, y0, z0, x1, y1, z1, name, over=True):
        """Both corners included."""
        s = self.v.shape
        x0, y0, z0 = (max(0, int(round(c))) for c in (x0, y0, z0))
        x1, y1, z1 = (min(m - 1, int(round(c))) for c, m in zip((x1, y1, z1), s))
        if x1 < x0 or y1 < y0 or z1 < z0:
            return
        part = self.v[x0 : x1 + 1, y0 : y1 + 1, z0 : z1 + 1]
        if name is None:
            part[:] = 0
        elif over:
            part[:] = self.pal[name]
        else:
            part[part == 0] = self.pal[name]

    def ball(self, x, y, z, r, name, squash=1.0, rough=0.0, over=False, keep=None):
        n = int(math.ceil(r * max(1, squash))) + 1
        s = self.v.shape
        for i in range(max(0, int(x) - n), min(s[0], int(x) + n + 1)):
            for j in range(max(0, int(y) - n), min(s[1], int(y) + n + 1)):
                for k in range(max(0, int(z) - n), min(s[2], int(z) + n + 1)):
                    d = math.sqrt((i - x) ** 2 + (j - y) ** 2 + ((k - z) / squash) ** 2)
                    if d <= r + (self.rng.random() - 0.5) * rough and (over or not self.v[i, j, k]):
                        if keep is None or keep(i, j, k):
                            self.v[i, j, k] = self.pal[name]

    def land(self, height, layers):
        """Fill columns up to `height`. `layers`: function(x grid, y grid, depth below the top) -> ids, or (top, under, deep)."""
        X, Y, Z = self.v.shape
        z = np.arange(Z)[None, None, :]
        h = np.clip(height.astype(int), 0, Z - 1)[:, :, None]
        depth = h - z
        if callable(layers):
            ids = layers(depth, h)
        else:
            top, under, deep = (self.pal[n] if isinstance(n, str) else n for n in layers)
            ids = np.where(depth == 0, np.broadcast_to(top if np.isscalar(top) else top[:, :, None], depth.shape), np.where(depth < 4, under, deep))
        self.v = np.where(depth >= 0, ids, self.v).astype(np.uint8)

    def bit(self, x, y, name, w=0.3, h=0.5, stem=None):
        """Something smaller than a block on top of the ground: a flower, a tuft, a torch."""
        z = self.top(x, y) + 1
        if z <= 0:
            return
        a, b = x + 0.2 + self.rng.random() * (0.6 - w), y + 0.2 + self.rng.random() * (0.6 - w)
        if stem:
            self.bits.append((a + w * 0.35, b + w * 0.35, z, w * 0.3, h, stem))
            z, h = z + h, w * 0.8
        self.bits.append((a, b, z, w, h, name))

    def top(self, x, y):
        col = np.nonzero(self.v[int(x), int(y)])[0]
        return int(col[-1]) if len(col) else -1


# ---- from blocks to a mesh -----------------------------------------------------------------

FACES = [
    ((1, 0, 0), [(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)]),
    ((-1, 0, 0), [(0, 1, 0), (0, 0, 0), (0, 0, 1), (0, 1, 1)]),
    ((0, 1, 0), [(1, 1, 0), (0, 1, 0), (0, 1, 1), (1, 1, 1)]),
    ((0, -1, 0), [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)]),
    ((0, 0, 1), [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)]),
    ((0, 0, -1), [(0, 1, 0), (1, 1, 0), (1, 0, 0), (0, 0, 0)]),
]


def mesh_of(vol, name, only=None, material=None, open_sides=True):
    """One object with the faces that touch air."""
    v = vol.v if only is None else np.where(np.isin(vol.v, [vol.pal[n] for n in only]), vol.v, 0)
    pad = np.pad(v, 1)
    rng = np.random.default_rng(7)
    verts, cols, glows = [], [], []
    tone = rng.random(v.shape)
    pick = rng.random(v.shape)
    for d, quad in FACES:
        near = pad[1 + d[0] : pad.shape[0] - 1 + d[0], 1 + d[1] : pad.shape[1] - 1 + d[1], 1 + d[2] : pad.shape[2] - 1 + d[2]]
        at = np.argwhere((v != 0) & (near == 0))
        if not open_sides:
            s = np.array(v.shape) - 1
            edge = ((np.array(d) == 1) & (at == s)).any(1) | ((np.array(d) == -1) & (at == 0)).any(1)
            at = at[~edge] if d[2] != 1 else at
        if not len(at):
            continue
        verts.append((at[:, None, :] + np.array(quad)[None]).reshape(-1, 3))
        ids = v[tuple(at.T)]
        c, g = np.zeros((len(at), 4)), np.zeros(len(at))
        for i in np.unique(ids):
            shades, glow, soft = vol.pal.rows[i]
            m = ids == i
            k = (pick[tuple(at[m].T)] * len(shades)).astype(int)
            c[m, :3] = np.array(shades)[k] * (1 + (tone[tuple(at[m].T)][:, None] - 0.5) * 2 * soft)
            g[m] = glow
        c[:, 3] = 1
        cols.append(c)
        glows.append(g)
    V = np.concatenate(verts).astype(np.float32)
    n = len(V) // 4
    me = bpy.data.meshes.new(name)
    me.vertices.add(len(V))
    me.vertices.foreach_set("co", V.ravel())
    me.loops.add(n * 4)
    me.loops.foreach_set("vertex_index", np.arange(n * 4, dtype=np.int32))
    me.polygons.add(n)
    me.polygons.foreach_set("loop_start", np.arange(0, n * 4, 4, dtype=np.int32))
    me.update()
    me.attributes.new("col", "FLOAT_COLOR", "FACE").data.foreach_set("color", np.concatenate(cols).astype(np.float32).ravel())
    me.attributes.new("glow", "FLOAT", "FACE").data.foreach_set("value", np.concatenate(glows).astype(np.float32))
    ob = bpy.data.objects.new(name, me)
    bpy.context.collection.objects.link(ob)
    if material:
        me.materials.append(material)
    print(f"{name}: {n} faces")
    return ob


def bits_of(vol, name, material=None):
    """The small things of a volume as one mesh."""
    if not vol.bits:
        return None
    rng = np.random.default_rng(5)
    verts, cols, glows = [], [], []
    for x, y, z, w, h, what in vol.bits:
        shades, glow, soft = vol.pal.rows[vol.pal[what]]
        c = np.array(shades[rng.integers(0, len(shades))]) * (1 + (rng.random() - 0.5) * 2 * soft)
        for _, quad in FACES[:5]:
            verts.append(np.array([x, y, z]) + np.array(quad) * np.array([w, w, h]))
            cols.append((*c, 1))
            glows.append(glow)
    V = np.concatenate(verts).astype(np.float32)
    n = len(V) // 4
    me = bpy.data.meshes.new(name)
    me.from_pydata(V.tolist(), [], np.arange(n * 4).reshape(-1, 4).tolist())
    me.attributes.new("col", "FLOAT_COLOR", "FACE").data.foreach_set("color", np.array(cols, np.float32).ravel())
    me.attributes.new("glow", "FLOAT", "FACE").data.foreach_set("value", np.array(glows, np.float32))
    ob = bpy.data.objects.new(name, me)
    bpy.context.collection.objects.link(ob)
    if material:
        me.materials.append(material)
    return ob


# ---- light and look ------------------------------------------------------------------------


class Look:
    """Sun, sky and haze of one picture. `sun` is the direction towards it (azimuth from +y, height), in degrees."""

    def __init__(self, zenith, horizon, sun=(40, 25), sun_colour="#ffe2b0", sun_power=4.0, glow=None, haze=0.0035, sky_power=1.0, stars=0, grain=0.07, start=30):
        self.zenith, self.horizon, self.sun_colour = rgb(zenith), rgb(horizon), rgb(sun_colour)
        self.glow = rgb(glow or horizon)
        a, h = map(math.radians, sun)
        self.dir = (math.sin(a) * math.cos(h), math.cos(a) * math.cos(h), math.sin(h))
        self.sun_power, self.haze, self.sky_power, self.stars, self.grain, self.start = sun_power, haze, sky_power, stars, grain, start


class Nodes:
    def __init__(self, tree):
        self.t = tree
        tree.nodes.clear()

    def __call__(self, kind, inputs=None, **props):
        n = self.t.nodes.new(kind)
        for k, v in props.items():
            setattr(n, k, v)
        for k, v in (inputs or {}).items():
            s = n.inputs[k]
            if isinstance(v, bpy.types.NodeSocket):
                self.t.links.new(v, s)
            else:
                s.default_value = v
        return n

    def math(self, op, a, b=None, clamp=False):
        n = self("ShaderNodeMath", operation=op, use_clamp=clamp)
        for i, v in enumerate((a, b)):
            if v is None:
                continue
            if isinstance(v, bpy.types.NodeSocket):
                self.t.links.new(v, n.inputs[i])
            else:
                n.inputs[i].default_value = v
        return n.outputs[0]

    def mix(self, fac, a, b):
        n = self("ShaderNodeMix", data_type="RGBA")
        for s, v in ((n.inputs[0], fac), (n.inputs[6], a), (n.inputs[7], b)):
            if isinstance(v, bpy.types.NodeSocket):
                self.t.links.new(v, s)
            else:
                s.default_value = (*v, 1) if isinstance(v, tuple) and len(v) == 3 else v
        return n.outputs[2]


def _sky(N, look, direction):
    """Colour of the sky seen in a direction: a gradient with a glow around the sun."""
    sep = N("ShaderNodeSeparateXYZ", {0: direction})
    up = N.math("POWER", N.math("MAXIMUM", sep.outputs[2], 0.0), 0.55, clamp=True)
    base = N.mix(up, look.horizon, look.zenith)
    dot = N("ShaderNodeVectorMath", {0: direction, 1: look.dir}, operation="DOT_PRODUCT").outputs["Value"]
    near = N.math("POWER", N.math("MAXIMUM", dot, 0.0), 6.0)
    return N.mix(N.math("MULTIPLY", near, 0.85), base, look.glow)


def material(look, name="blocks", rough=0.85, water=None, haze=True):
    m = bpy.data.materials.new(name)
    N = Nodes(m.node_tree)
    out = N("ShaderNodeOutputMaterial")
    geo = N("ShaderNodeNewGeometry")
    if water:
        wave = N("ShaderNodeTexNoise", {"Vector": geo.outputs["Position"], "Scale": 0.9, "Detail": 2.0})
        bump = N("ShaderNodeBump", {"Height": wave.outputs[0], "Strength": 0.09, "Distance": 1.0})
        shade = N("ShaderNodeBsdfPrincipled", {"Base Color": (*rgb(water), 1), "Roughness": 0.06, "IOR": 1.33, "Normal": bump.outputs[0], "Metallic": 0.0, "Specular IOR Level": 0.8, "Alpha": 0.86})
    else:
        col = N("ShaderNodeAttribute", attribute_name="col").outputs["Color"]
        glow = N("ShaderNodeAttribute", attribute_name="glow").outputs["Fac"]
        # Each block face gets a faint pattern of eight by eight squares, like painted wood.
        cell = N("ShaderNodeVectorMath", {0: N("ShaderNodeVectorMath", {0: N("ShaderNodeVectorMath", {0: geo.outputs["Position"], 1: N("ShaderNodeVectorMath", {0: geo.outputs["Normal"], 1: (0.01, 0.01, 0.01)}, operation="MULTIPLY").outputs[0]}, operation="SUBTRACT").outputs[0], 1: (6, 6, 6)}, operation="MULTIPLY").outputs[0]}, operation="FLOOR").outputs[0]
        grain = N("ShaderNodeTexWhiteNoise", {"Vector": cell}, noise_dimensions="3D").outputs[0]
        gain = N.math("ADD", 1.0 - look.grain, N.math("MULTIPLY", grain, look.grain * 2))
        col2 = N("ShaderNodeVectorMath", {0: col}, operation="SCALE")
        N.t.links.new(gain, col2.inputs["Scale"])
        shade = N("ShaderNodeBsdfPrincipled", {"Base Color": col2.outputs[0], "Roughness": rough, "Emission Color": col, "Emission Strength": glow, "Specular IOR Level": 0.25})
    result = shade.outputs[0]
    if haze and look.haze:
        view = N("ShaderNodeVectorMath", {0: geo.outputs["Incoming"], 1: (-1, -1, -1)}, operation="MULTIPLY").outputs[0]
        far = N.math("MAXIMUM", N.math("SUBTRACT", N("ShaderNodeCameraData").outputs["View Distance"], float(look.start)), 0.0)
        fac = N.math("SUBTRACT", 1.0, N.math("EXPONENT", N.math("MULTIPLY", far, -look.haze)))
        fac = N.math("MULTIPLY", fac, N("ShaderNodeLightPath").outputs["Is Camera Ray"])
        air = N("ShaderNodeEmission", {"Color": _sky(N, look, view), "Strength": look.sky_power})
        result = N("ShaderNodeMixShader", {0: fac, 1: result, 2: air.outputs[0]}).outputs[0]
    N.t.links.new(result, out.inputs[0])
    return m


def world(look, visible=True):
    w = bpy.data.worlds.new("sky")
    bpy.context.scene.world = w
    N = Nodes(w.node_tree)
    way = N("ShaderNodeTexCoord").outputs["Generated"]
    col = _sky(N, look, way)
    if look.stars:
        cells = N("ShaderNodeTexVoronoi", {"Vector": way, "Scale": 95.0})
        star = N.math("LESS_THAN", cells.outputs["Distance"], 0.07)
        rnd = N("ShaderNodeSeparateColor", {0: cells.outputs["Color"]}).outputs[0]
        star = N.math("MULTIPLY", N.math("MULTIPLY", star, N.math("POWER", rnd, 3.0)), float(look.stars))
        up = N.math("MULTIPLY", N.math("MAXIMUM", N("ShaderNodeSeparateXYZ", {0: way}).outputs[2], 0.0), 3.0, clamp=True)
        col = N.mix(N.math("MULTIPLY", star, up, clamp=True), col, (3.0, 3.2, 3.6))
    bg = N("ShaderNodeBackground", {"Color": col, "Strength": look.sky_power})
    N.t.links.new(bg.outputs[0], N("ShaderNodeOutputWorld").inputs[0])


def sun(look, softness=1.4):
    if not look.sun_power:
        return
    l = bpy.data.lights.new("sun", "SUN")
    l.energy, l.color, l.angle = look.sun_power, look.sun_colour, math.radians(softness)
    o = bpy.data.objects.new("sun", l)
    bpy.context.collection.objects.link(o)
    from mathutils import Vector

    o.rotation_euler = Vector(look.dir).to_track_quat("Z", "Y").to_euler()


def lamp(at, colour, power, size=0.6):
    l = bpy.data.lights.new("lamp", "POINT")
    l.energy, l.color, l.shadow_soft_size = power, rgb(colour), size
    o = bpy.data.objects.new("lamp", l)
    o.location = at
    bpy.context.collection.objects.link(o)


def camera(at, to, lens=35, blur=None, ortho=None):
    from mathutils import Vector

    c = bpy.data.cameras.new("cam")
    c.lens, c.clip_end = lens, 5000
    if ortho:
        c.type, c.ortho_scale = "ORTHO", ortho
    if blur:
        c.dof.use_dof, c.dof.focus_distance, c.dof.aperture_fstop = True, blur[0], blur[1]
    o = bpy.data.objects.new("cam", c)
    o.location = at
    o.rotation_euler = (Vector(to) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    bpy.context.collection.objects.link(o)
    bpy.context.scene.camera = o


def fresh():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def render(path, w, h, samples=96, alpha=False, exposure=0.0, view="Khronos PBR Neutral", look="None"):
    s = bpy.context.scene
    s.render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            if any(d.type == kind for d in prefs.devices):
                for d in prefs.devices:
                    d.use = d.type == kind
                s.cycles.device = "GPU"
                break
        except TypeError:
            pass
    s.cycles.samples, s.cycles.use_denoising, s.cycles.use_adaptive_sampling = samples, True, True
    s.cycles.max_bounces, s.cycles.diffuse_bounces, s.cycles.transparent_max_bounces = 6, 3, 8
    s.render.resolution_x, s.render.resolution_y, s.render.resolution_percentage = w, h, 100
    s.render.film_transparent = alpha
    s.render.image_settings.file_format = "PNG"
    s.render.image_settings.color_mode = "RGBA" if alpha else "RGB"
    s.view_settings.view_transform = view
    try:
        s.view_settings.look = look
    except TypeError:
        pass
    s.view_settings.exposure = exposure
    s.render.filepath = path
    bpy.ops.render.render(write_still=True)
