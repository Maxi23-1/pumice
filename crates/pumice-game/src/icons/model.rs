//! From an item id to quads, following the files of the game: item definitions, models with their
//! parents, layered flat items and the few things the game draws with code.

use super::raster::{Affine, Quad, V3};
use super::{old, special, tint};
use image::RgbaImage;
use pumice_base::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Where files of the game come from. Paths look like `assets/minecraft/models/item/apple.json`.
pub trait Files {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

/// An item with the parts of its data that change how it looks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Item {
    pub namespace: String,
    pub id: String,
    /// The second number of items before 1.13.
    pub damage: u32,
    /// Dyed leather.
    pub color: Option<u32>,
    pub potion: Option<String>,
    /// Material of an armour trim.
    pub trim: Option<String>,
    /// Pattern and colour, lowest first, of banners and shields.
    pub patterns: Vec<(String, String)>,
    /// Colour of a shield with patterns.
    pub base: Option<String>,
}

/// `minecraft:item/apple` or `item/apple`.
pub fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Builtin {
    #[default]
    None,
    /// Flat layers.
    Generated,
    /// Drawn by code.
    Entity,
}

/// A model with everything its parents add.
#[derive(Default)]
struct Model {
    textures: HashMap<String, String>,
    elements: Vec<Value>,
    display: Option<Affine>,
    front: Option<bool>,
    builtin: Builtin,
}

/// Loads and remembers files while one item is drawn.
pub struct Scene<'a> {
    files: &'a dyn Files,
    textures: RefCell<HashMap<String, Option<Arc<RgbaImage>>>>,
}

fn floats<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let a = v.as_array()?;
    let mut out = [0.0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = a.get(i)?.as_f64()? as f32;
    }
    Some(out)
}

/// The `gui` part of `display`. Coordinates of the result are pixels of the slot.
fn display(v: &Value) -> Affine {
    let of = |k: &str, d: V3| v.get(k).and_then(floats::<3>).unwrap_or(d);
    let move_ = of("translation", [0.0; 3]).map(|t| t.clamp(-80.0, 80.0) + 8.0);
    Affine::shift(move_)
        .then_inner(&Affine::turns(of("rotation", [0.0; 3])))
        .then_inner(&Affine::scale(of("scale", [1.0; 3]).map(|s| s.min(4.0))))
        .then_inner(&Affine::shift([-8.0; 3]))
}

/// `transformation` of an item definition. Its unit is a block.
fn transformation(v: &Value) -> Affine {
    let t = v.get("translation").and_then(floats::<3>).unwrap_or_default().map(|t| t * 16.0);
    let q = |k: &str| v.get(k).and_then(floats::<4>).map_or(Affine::ID, Affine::quaternion);
    let s = v.get("scale").and_then(floats::<3>).unwrap_or([1.0; 3]);
    Affine::shift(t).then_inner(&q("left_rotation")).then_inner(&Affine::scale(s)).then_inner(&q("right_rotation"))
}

impl<'a> Scene<'a> {
    pub fn new(files: &'a dyn Files) -> Self {
        Self { files, textures: RefCell::default() }
    }

    fn json(&self, path: &str) -> Option<Value> {
        let bytes = self.files.read(path)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        serde_json::from_slice(bytes).ok()
    }

    pub fn has(&self, path: &str) -> bool {
        self.files.read(path).is_some()
    }

    /// A texture by its id. Of an animation, the first picture.
    pub fn texture(&self, id: &str) -> Option<Arc<RgbaImage>> {
        if let Some(hit) = self.textures.borrow().get(id) {
            return hit.clone();
        }
        let (ns, path) = split(id);
        let path = path.strip_prefix("textures/").unwrap_or(path);
        let path = path.strip_suffix(".png").unwrap_or(path);
        let file = format!("assets/{ns}/textures/{path}.png");
        let image = self.files.read(&file).and_then(|b| decode(&b)).or_else(|| self.recoloured(ns, path)).map(|img| {
            let (w, h) = img.dimensions();
            let moves = h > w && self.json(&format!("{file}.mcmeta")).is_some_and(|m| m.get("animation").is_some());
            Arc::new(if moves { image::imageops::crop_imm(&img, 0, 0, w, w).to_image() } else { img })
        });
        self.textures.borrow_mut().insert(id.to_string(), image.clone());
        image
    }

    /// `trims/items/boots_trim_quartz` has no file: the game paints `boots_trim` in the colours of quartz.
    fn recoloured(&self, ns: &str, path: &str) -> Option<RgbaImage> {
        path.strip_prefix("trims/items/")?;
        let read = |p: &str| self.files.read(&format!("assets/{ns}/textures/{p}.png")).and_then(|b| decode(&b));
        let palette = |name: &str| read(&format!("trims/color_palettes/{name}")).or_else(|| read(&format!("palettes/trim/{name}")));
        let at = path.find("_trim_")? + 5;
        let mut img = read(&path[..at])?;
        let (from, to) = (palette("trim_palette")?, palette(&path[at + 1..])?);
        for p in img.pixels_mut().filter(|p| p.0[3] > 0) {
            let hit = from.pixels().position(|c| c.0[..3] == p.0[..3]);
            if let Some(c) = hit.and_then(|i| to.pixels().nth(i)) {
                p.0[..3].copy_from_slice(&c.0[..3]);
            }
        }
        Some(img)
    }

    fn model(&self, id: &str) -> Option<Model> {
        let mut out = Model::default();
        let mut next = id.to_string();
        for _ in 0..32 {
            match split(&next).1 {
                "builtin/generated" => out.builtin = Builtin::Generated,
                "builtin/entity" => out.builtin = Builtin::Entity,
                path => {
                    let json = self.json(&format!("assets/{}/models/{path}.json", split(&next).0))?;
                    let parent = json.get("parent").and_then(Value::as_str).map(str::to_owned);
                    self.add(&mut out, json);
                    if let Some(p) = parent {
                        next = p;
                        continue;
                    }
                }
            }
            break;
        }
        Some(out)
    }

    /// Take from a parent what the child did not say.
    fn add(&self, out: &mut Model, mut json: Value) {
        if let Some(t) = json.get("textures").and_then(Value::as_object) {
            for (k, v) in t {
                if let Some(v) = v.as_str().or_else(|| v.get("sprite").and_then(Value::as_str)) {
                    out.textures.entry(k.clone()).or_insert_with(|| v.to_string());
                }
            }
        }
        out.display = out.display.or_else(|| json.pointer("/display/gui").map(display));
        out.front = out.front.or_else(|| Some(json.get("gui_light")?.as_str()? == "front"));
        if out.elements.is_empty() {
            if let Some(Value::Array(e)) = json.get_mut("elements").map(Value::take) {
                out.elements = e;
            }
            // Models that Forge and NeoForge put together from parts.
            for part in json.get("children").and_then(Value::as_object).into_iter().flat_map(|c| c.values()).chain(json.get("base")) {
                self.add(out, part.clone());
                if let Some(m) = part.get("parent").and_then(Value::as_str).and_then(|p| self.model(p)) {
                    for (k, v) in m.textures {
                        out.textures.entry(k).or_insert(v);
                    }
                    out.elements.extend(m.elements);
                }
            }
        }
    }

    /// Everything to draw for an item, or nothing when these files do not know it.
    pub fn item(&self, item: &Item) -> Vec<Quad> {
        let ns = item.namespace.as_str();
        for name in old::names(item) {
            if let Some(def) = self.json(&format!("assets/{ns}/items/{name}.json")) {
                let quads = self.definition(def.get("model").unwrap_or(&Value::Null), item, &Affine::ID);
                if !quads.is_empty() {
                    return quads;
                }
            }
            for folder in ["item", "block"] {
                let quads = self.by_model(&format!("{ns}:{folder}/{name}"), item, &name);
                if !quads.is_empty() {
                    return quads;
                }
            }
        }
        vec![]
    }

    /// Before 1.8 there were no models, and some mods build theirs with code. The name of the
    /// texture is usually that of the item.
    pub fn guess(&self, item: &Item) -> Vec<Quad> {
        let ns = item.namespace.as_str();
        let any = |folders: [&str; 2], name: &str| folders.iter().find_map(|f| self.texture(&format!("{ns}:{f}/{name}")));
        for name in old::names(item).iter().chain(&old::textures(item)) {
            if let Some(t) = any(["item", "items"], name) {
                return vec![flat(t, 0, [255; 3], &Affine::ID)];
            }
            let block = |suffix: &[&str]| suffix.iter().find_map(|s| any(["block", "blocks"], &format!("{name}{s}")));
            if let Some(side) = block(&["", "_side", "_front", "_top"]) {
                if side.pixels().any(|p| p.0[3] == 0) {
                    return vec![flat(side, 0, [255; 3], &Affine::ID)];
                }
                let front = block(&["_front", "_side", ""]).unwrap_or_else(|| side.clone());
                let top = block(&["_top", ""]).unwrap_or_else(|| side.clone());
                return cube(side, front, top);
            }
        }
        vec![]
    }

    /// One model by its id, such as `minecraft:block/stone`.
    pub fn by_model(&self, id: &str, item: &Item, name: &str) -> Vec<Quad> {
        let Some(m) = self.model(id) else { return vec![] };
        let tints = tint::of_old_item(self, name, item);
        self.quads(&m, item, name, &tints, &Affine::ID)
    }

    /// Follow a definition from `assets/<namespace>/items` (1.21.4 and later).
    fn definition(&self, v: &Value, item: &Item, outer: &Affine) -> Vec<Quad> {
        let own = v.get("transformation").map(transformation);
        let outer = own.map_or(*outer, |t| outer.then_inner(&t));
        let next = |v: Option<&Value>| v.map(|v| self.definition(v, item, &outer)).unwrap_or_default();
        let property = v.get("property").and_then(Value::as_str).map_or("", |p| split(p).1);
        match v.get("type").and_then(Value::as_str).map_or("", |t| split(t).1) {
            "model" => {
                let Some(m) = v.get("model").and_then(Value::as_str).and_then(|id| self.model(id)) else { return vec![] };
                let tints: Vec<_> = v
                    .get("tints")
                    .and_then(Value::as_array)
                    .map(|t| t.iter().map(|t| tint::of_definition(self, t, item)).collect())
                    .unwrap_or_default();
                self.quads(&m, item, &item.id, &tints, &outer)
            }
            "composite" => v.get("models").and_then(Value::as_array).into_iter().flatten().flat_map(|m| next(Some(m))).collect(),
            // Nothing is being used, broken or carried in a picture.
            "condition" => next(v.get("on_false")),
            "select" => {
                let wanted = match property {
                    "display_context" => Some("gui"),
                    "context_dimension" => Some("overworld"),
                    "trim_material" => item.trim.as_deref().map(|t| split(t).1),
                    _ => None,
                };
                let is = |w: &Value| w.as_str().is_some_and(|w| Some(split(w).1) == wanted);
                let case = v.get("cases").and_then(Value::as_array).into_iter().flatten().find(|c| {
                    let when = c.get("when").unwrap_or(&Value::Null);
                    is(when) || when.as_array().is_some_and(|a| a.iter().any(is))
                });
                next(case.and_then(|c| c.get("model")).or_else(|| v.get("fallback")))
            }
            "range_dispatch" => {
                let entries = v.get("entries").and_then(Value::as_array).into_iter().flatten();
                let at = |e: &Value| e.get("threshold").and_then(Value::as_f64).unwrap_or(f64::MAX);
                let hit = entries.filter(|e| at(e) <= 0.0).max_by(|a, b| at(a).total_cmp(&at(b)));
                next(hit.and_then(|e| e.get("model")).or_else(|| v.get("fallback")))
            }
            "special" => {
                let base = v.get("base").and_then(Value::as_str).and_then(|id| self.model(id)).unwrap_or_default();
                let inner = v.get("model").unwrap_or(&Value::Null);
                let kind = special::Kind::of_definition(inner, item);
                self.special(&base, kind, item)
            }
            _ => vec![],
        }
    }

    fn special(&self, base: &Model, kind: Option<special::Kind>, item: &Item) -> Vec<Quad> {
        let view = base.display.unwrap_or(Affine::ID);
        let shaded = !base.front.unwrap_or(false);
        let quads = kind.map(|k| special::build(self, &k, item)).unwrap_or_default();
        quads.into_iter().map(|q| Quad { shaded, ..q.apply(&view) }).collect()
    }

    fn quads(&self, m: &Model, item: &Item, name: &str, tints: &[[u8; 3]], outer: &Affine) -> Vec<Quad> {
        let view = m.display.unwrap_or(Affine::ID);
        if m.builtin == Builtin::Entity || (m.elements.is_empty() && m.builtin == Builtin::None) {
            let quads = self.special(m, special::Kind::of_name(name), item);
            if !quads.is_empty() {
                return quads;
            }
            // Shapes from other formats: at least the texture they are made of.
            let part = ["layer0", "all", "side", "texture", "0", "particle"].iter().find_map(|k| self.slot(m, &format!("#{k}")));
            return part.map(|t| vec![flat(t, 0, [255; 3], &Affine::ID)]).unwrap_or_default();
        }
        if m.elements.is_empty() {
            let front = m.display.map_or(Affine::ID, |d| d.then_inner(outer));
            let layers = (0..8).map_while(|i| m.textures.contains_key(&format!("layer{i}")).then_some(i));
            return layers
                .filter_map(|i| Some(flat(self.slot(m, &format!("#layer{i}"))?, i, tints.get(i).copied().unwrap_or([255; 3]), &front)))
                .collect();
        }
        let shaded = !m.front.unwrap_or(false);
        let view = view.then_inner(outer);
        m.elements.iter().flat_map(|e| self.element(m, e, tints)).map(|q| Quad { shaded, ..q.apply(&view) }).collect()
    }

    /// Follow `#side` to a texture.
    fn slot(&self, m: &Model, name: &str) -> Option<Arc<RgbaImage>> {
        let mut name = name;
        for _ in 0..16 {
            match name.strip_prefix('#') {
                Some(key) => name = m.textures.get(key)?,
                // Old models leave the `#` out.
                None => return m.textures.get(name).map_or_else(|| self.texture(name), |t| self.texture(t)),
            }
        }
        None
    }

    fn element(&self, m: &Model, e: &Value, tints: &[[u8; 3]]) -> Vec<Quad> {
        let (Some(a), Some(b)) = (e.get("from").and_then(floats::<3>), e.get("to").and_then(floats::<3>)) else { return vec![] };
        let turn = e.get("rotation").map(rotation);
        let faces = e.get("faces").and_then(Value::as_object);
        faces
            .into_iter()
            .flatten()
            .filter_map(|(side, f)| {
                let face = Face::of(side)?;
                let texture = self.slot(m, f.get("texture")?.as_str()?)?;
                let [u1, v1, u2, v2] = f.get("uv").and_then(floats::<4>).unwrap_or_else(|| face.default_uv(a, b)).map(|v| v / 16.0);
                let corners = [[u1, v1], [u1, v2], [u2, v2], [u2, v1]];
                let shift = f.get("rotation").and_then(Value::as_i64).map_or(0, |r| (r.rem_euclid(360) / 90) as usize);
                let index = f.get("tintindex").and_then(Value::as_i64).and_then(|i| usize::try_from(i).ok());
                let q = Quad {
                    at: face.corners(a, b),
                    uv: [0, 1, 2, 3].map(|i| corners[(i + shift) % 4]),
                    normal: face.normal(),
                    texture,
                    tint: index.and_then(|i| tints.get(i)).copied().unwrap_or([255; 3]),
                    shaded: true,
                    both: false,
                };
                Some(match &turn {
                    Some(t) => q.apply(t),
                    None => q,
                })
            })
            .collect()
    }
}

fn rotation(v: &Value) -> Affine {
    let origin = v.get("origin").and_then(floats::<3>).unwrap_or([8.0; 3]);
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let axis = v.get("axis").and_then(Value::as_str).and_then(|a| ["x", "y", "z"].iter().position(|x| *x == a));
    let (turn, angle) = match axis {
        Some(a) => (Affine::turn(a, n("angle")), n("angle")),
        None => (Affine::turns([n("x"), n("y"), n("z")]), 0.0),
    };
    let grow = match (v.get("rescale").and_then(Value::as_bool), axis) {
        (Some(true), Some(a)) => {
            let s = 1.0 / angle.to_radians().cos().abs().max(0.1);
            Affine::scale([0, 1, 2].map(|i| if i == a { 1.0 } else { s }))
        }
        _ => Affine::ID,
    };
    turn.then_inner(&grow).around(origin)
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    r.limits(limits);
    r.decode().ok().map(|i| i.to_rgba8())
}

/// A layer of a flat item, a bit in front of the one below it.
fn flat(texture: Arc<RgbaImage>, layer: usize, tint: [u8; 3], view: &Affine) -> Quad {
    let z = 8.5 + layer as f32 * 0.01;
    let q = Quad {
        at: [[0.0, 16.0, z], [0.0, 0.0, z], [16.0, 0.0, z], [16.0, 16.0, z]],
        uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
        normal: [0.0, 0.0, 1.0],
        texture,
        tint,
        shaded: false,
        both: true,
    };
    q.apply(view)
}

/// A whole block seen the usual way. The front is on the right, like that of a furnace.
fn cube(side: Arc<RgbaImage>, front: Arc<RgbaImage>, top: Arc<RgbaImage>) -> Vec<Quad> {
    let view = display(&json!({"rotation": [30, 225, 0], "scale": [0.625, 0.625, 0.625]}));
    let (a, b) = ([0.0; 3], [16.0; 3]);
    [(Face::Up, top), (Face::East, side), (Face::North, front)]
        .into_iter()
        .map(|(f, texture)| {
            Quad {
                at: f.corners(a, b),
                uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
                normal: f.normal(),
                texture,
                tint: [255; 3],
                shaded: true,
                both: false,
            }
            .apply(&view)
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
enum Face {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Face {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "down" | "bottom" => Self::Down,
            "up" => Self::Up,
            "north" => Self::North,
            "south" => Self::South,
            "west" => Self::West,
            "east" => Self::East,
            _ => return None,
        })
    }
    fn normal(self) -> V3 {
        match self {
            Self::Down => [0.0, -1.0, 0.0],
            Self::Up => [0.0, 1.0, 0.0],
            Self::North => [0.0, 0.0, -1.0],
            Self::South => [0.0, 0.0, 1.0],
            Self::West => [-1.0, 0.0, 0.0],
            Self::East => [1.0, 0.0, 0.0],
        }
    }
    /// Top left, bottom left, bottom right and top right, seen from outside.
    fn corners(self, a: V3, b: V3) -> [V3; 4] {
        let ([x1, y1, z1], [x2, y2, z2]) = (a, b);
        match self {
            Self::Down => [[x1, y1, z2], [x1, y1, z1], [x2, y1, z1], [x2, y1, z2]],
            Self::Up => [[x1, y2, z1], [x1, y2, z2], [x2, y2, z2], [x2, y2, z1]],
            Self::North => [[x2, y2, z1], [x2, y1, z1], [x1, y1, z1], [x1, y2, z1]],
            Self::South => [[x1, y2, z2], [x1, y1, z2], [x2, y1, z2], [x2, y2, z2]],
            Self::West => [[x1, y2, z1], [x1, y1, z1], [x1, y1, z2], [x1, y2, z2]],
            Self::East => [[x2, y2, z2], [x2, y1, z2], [x2, y1, z1], [x2, y2, z1]],
        }
    }
    /// The part of the texture that lies where the face lies.
    fn default_uv(self, a: V3, b: V3) -> [f32; 4] {
        let ([x1, y1, z1], [x2, y2, z2]) = (a, b);
        match self {
            Self::Down => [x1, 16.0 - z2, x2, 16.0 - z1],
            Self::Up => [x1, z1, x2, z2],
            Self::North => [16.0 - x2, 16.0 - y2, 16.0 - x1, 16.0 - y1],
            Self::South => [x1, 16.0 - y2, x2, 16.0 - y1],
            Self::West => [z1, 16.0 - y2, z2, 16.0 - y1],
            Self::East => [16.0 - z2, 16.0 - y2, 16.0 - z1, 16.0 - y1],
        }
    }
}
