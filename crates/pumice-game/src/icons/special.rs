//! Chests, shulker boxes, beds, heads, banners and shields: things the game draws with code, whose
//! textures are unfolded boxes.

use super::model::{Item, Scene, split};
use super::raster::{Affine, Quad, V3};
use super::tint;
use image::{Rgba, RgbaImage};
use pumice_base::prelude::*;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Chest(String),
    Shulker(String),
    Bed(String),
    Banner(String),
    Head(String),
    Shield,
    Conduit,
    Pot,
    Trident,
    Golem(String),
}

impl Kind {
    pub fn of_definition(v: &Value, item: &Item) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map_or(String::new(), |t| split(t).1.to_string());
        Some(match split(v.get("type")?.as_str()?).1 {
            "chest" => Self::Chest(s("texture")),
            "shulker_box" => Self::Shulker(s("texture")),
            "bed" => Self::Bed(s("texture")),
            "banner" => Self::Banner(s("color")),
            "head" => Self::Head(s("kind")),
            "player_head" => Self::Head("player".into()),
            "shield" => Self::Shield,
            "conduit" => Self::Conduit,
            "decorated_pot" => Self::Pot,
            "trident" => Self::Trident,
            "copper_golem_statue" => Self::Golem(s("texture")),
            _ => return Self::of_name(&item.id),
        })
    }

    /// Before 1.21.4 only the code knew what an item looks like.
    pub fn of_name(name: &str) -> Option<Self> {
        let before = |end: &str| name.strip_suffix(end).map(str::to_owned);
        Some(match name {
            "chest" => Self::Chest("normal".into()),
            "trapped_chest" => Self::Chest("trapped".into()),
            "ender_chest" => Self::Chest("ender".into()),
            "shulker_box" => Self::Shulker("shulker".into()),
            "shield" => Self::Shield,
            "conduit" => Self::Conduit,
            "decorated_pot" => Self::Pot,
            "bed" => Self::Bed("red".into()),
            "banner" => Self::Banner("white".into()),
            "skull_skeleton" => Self::Head("skeleton".into()),
            "skull_wither" => Self::Head("wither_skeleton".into()),
            "skull_zombie" => Self::Head("zombie".into()),
            "skull_char" => Self::Head("player".into()),
            "skull_creeper" => Self::Head("creeper".into()),
            "skull_dragon" => Self::Head("dragon".into()),
            _ => {
                if let Some(c) = before("_shulker_box") {
                    Self::Shulker(format!("shulker_{c}"))
                } else if let Some(c) = before("_bed") {
                    Self::Bed(c)
                } else if let Some(c) = before("_banner") {
                    Self::Banner(c)
                } else {
                    Self::Head(before("_head").or_else(|| before("_skull"))?)
                }
            }
        })
    }
}

/// An unfolded box. `corner` is where its texture starts and `sheet` the size the texture is drawn for.
struct Cuboid<'a> {
    texture: &'a Arc<RgbaImage>,
    sheet: [f32; 2],
    corner: [f32; 2],
    from: V3,
    size: V3,
    /// Makes the box bigger without changing its texture.
    grow: f32,
    tint: [u8; 3],
}

impl Cuboid<'_> {
    /// The layout every mob texture of the game uses: top and bottom above, the four sides below.
    fn quads(&self, m: &Affine, out: &mut Vec<Quad>) {
        let [u, v] = self.corner;
        let [w, h, d] = self.size;
        let a = self.from.map(|x| x - self.grow);
        let b = [0, 1, 2].map(|i| self.from[i] + self.size[i] + self.grow);
        let p = |x: usize, y: usize, z: usize| [[a, b][x][0], [a, b][y][1], [a, b][z][2]];
        type Side = ([V3; 4], [f32; 4], V3);
        let sides: [Side; 6] = [
            ([p(1, 0, 1), p(0, 0, 1), p(0, 0, 0), p(1, 0, 0)], [u + d, v, u + d + w, v + d], [0.0, -1.0, 0.0]),
            ([p(1, 1, 0), p(0, 1, 0), p(0, 1, 1), p(1, 1, 1)], [u + d + w, v + d, u + d + w + w, v], [0.0, 1.0, 0.0]),
            ([p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)], [u, v + d, u + d, v + d + h], [-1.0, 0.0, 0.0]),
            ([p(1, 0, 0), p(0, 0, 0), p(0, 1, 0), p(1, 1, 0)], [u + d, v + d, u + d + w, v + d + h], [0.0, 0.0, -1.0]),
            ([p(1, 0, 1), p(1, 0, 0), p(1, 1, 0), p(1, 1, 1)], [u + d + w, v + d, u + d + w + d, v + d + h], [1.0, 0.0, 0.0]),
            ([p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)], [u + d + w + d, v + d, u + d + w + d + w, v + d + h], [0.0, 0.0, 1.0]),
        ];
        for (at, [u1, v1, u2, v2], normal) in sides {
            let uv = [[u2, v1], [u1, v1], [u1, v2], [u2, v2]].map(|[x, y]| [x / self.sheet[0], y / self.sheet[1]]);
            let q = Quad { at, uv, normal, texture: self.texture.clone(), tint: self.tint, shaded: true, both: false };
            out.push(q.apply(m));
        }
    }
}

struct Builder<'a> {
    texture: Arc<RgbaImage>,
    sheet: [f32; 2],
    pose: &'a Affine,
    out: Vec<Quad>,
}

impl Builder<'_> {
    fn cube(&mut self, corner: [f32; 2], from: V3, size: V3) -> &mut Self {
        self.grown(corner, from, size, 0.0)
    }
    fn grown(&mut self, corner: [f32; 2], from: V3, size: V3, grow: f32) -> &mut Self {
        Cuboid { texture: &self.texture, sheet: self.sheet, corner, from, size, grow, tint: [255; 3] }.quads(self.pose, &mut self.out);
        self
    }
}

/// Mobs are modelled upside down, looking away. This puts one on the ground of a block.
fn upright(height: f32) -> Affine {
    Affine::shift([8.0, height, 8.0]).then_inner(&Affine::scale([1.0, -1.0, -1.0]))
}

pub fn build(s: &Scene, kind: &Kind, item: &Item) -> Vec<Quad> {
    let first = |names: &[String]| names.iter().find_map(|n| s.texture(&format!("entity/{n}")));
    let start =
        |texture: Option<Arc<RgbaImage>>, sheet, pose| texture.map(|texture| Builder { texture, sheet, pose, out: Vec::with_capacity(18) });
    match kind {
        Kind::Chest(name) => {
            // Since 1.15 the texture is upside down, and the model is not any more.
            let modern = s.has("assets/minecraft/textures/entity/chest/normal_left.png");
            let pose = if modern { Affine::ID } else { Affine::shift([0.0, 16.0, 16.0]).then_inner(&Affine::scale([1.0, -1.0, -1.0])) };
            let Some(mut b) = start(first(&[format!("chest/{name}"), "chest/normal".into()]), [64.0, 64.0], &pose) else { return vec![] };
            if modern {
                b.cube([0.0, 19.0], [1.0, 0.0, 1.0], [14.0, 10.0, 14.0]);
                b.cube([0.0, 0.0], [1.0, 9.0, 1.0], [14.0, 5.0, 14.0]);
                b.cube([0.0, 0.0], [7.0, 7.0, 15.0], [2.0, 4.0, 1.0]);
            } else {
                b.cube([0.0, 19.0], [1.0, 6.0, 1.0], [14.0, 10.0, 14.0]);
                b.cube([0.0, 0.0], [1.0, 2.0, 1.0], [14.0, 5.0, 14.0]);
                b.cube([0.0, 0.0], [7.0, 5.0, 0.0], [2.0, 4.0, 1.0]);
            }
            b.out
        }
        Kind::Shulker(name) => {
            let plain = "shulker/shulker".to_string();
            let old = name.replace("light_gray", "silver");
            let texture = first(&[format!("shulker/{name}"), format!("shulker/{old}"), plain, "shulker/shulker_purple".into()]);
            let Some(mut b) = start(texture, [64.0, 64.0], &const { SHULKER }) else { return vec![] };
            b.cube([0.0, 28.0], [-8.0, -8.0, -8.0], [16.0, 8.0, 16.0]);
            b.cube([0.0, 0.0], [-8.0, -16.0, -8.0], [16.0, 12.0, 16.0]);
            b.out
        }
        Kind::Bed(color) => {
            let texture = first(&[format!("bed/{color}"), "bed/red".into(), "bed".into()]);
            // The mattress is a standing box laid down, with the pillow far from the viewer.
            let lay = |z: f32| {
                Affine::shift([0.0, 9.0, z]).then_inner(&Affine::turn(0, 90.0)).then_inner(&Affine::turn(2, 180.0).around([8.0, 8.0, 8.0]))
            };
            let (head, foot) = (lay(0.0), lay(-16.0));
            let Some(mut b) = start(texture.clone(), [64.0, 64.0], &head) else { return vec![] };
            b.cube([0.0, 0.0], [0.0, 0.0, 0.0], [16.0, 16.0, 6.0]);
            b.cube([50.0, 6.0], [0.0, 0.0, 6.0], [3.0, 3.0, 3.0]);
            b.cube([50.0, 18.0], [13.0, 0.0, 6.0], [3.0, 3.0, 3.0]);
            let mut out = b.out;
            let Some(mut b) = start(texture, [64.0, 64.0], &foot) else { return vec![] };
            b.cube([0.0, 22.0], [0.0, 0.0, 0.0], [16.0, 16.0, 6.0]);
            b.cube([50.0, 0.0], [0.0, 13.0, 6.0], [3.0, 3.0, 3.0]);
            b.cube([50.0, 12.0], [13.0, 13.0, 6.0], [3.0, 3.0, 3.0]);
            out.extend(b.out);
            out
        }
        Kind::Banner(color) => {
            let Some(base) = first(&["banner/banner_base".into(), "banner_base".into()]) else { return vec![] };
            let k = 2.0 / 3.0;
            let pose = Affine::shift([8.0, 8.0, 8.0]).then_inner(&Affine::scale([k, -k, -k]));
            let cloth = patterned(s, &base, "banner", color, &item.patterns);
            let mut b = Builder { texture: base, sheet: [64.0, 64.0], pose: &pose, out: vec![] };
            b.cube([44.0, 0.0], [-1.0, -30.0, -1.0], [2.0, 42.0, 2.0]);
            b.cube([0.0, 42.0], [-10.0, -32.0, -1.0], [20.0, 2.0, 2.0]);
            b.texture = cloth;
            b.cube([0.0, 0.0], [-10.0, -32.0, -2.0], [20.0, 40.0, 1.0]);
            b.out
        }
        Kind::Shield => {
            let plain = item.base.is_none() && item.patterns.is_empty();
            let name = if plain { "shield_base_nopattern" } else { "shield_base" };
            let Some(mut texture) = first(&[format!("shield/{name}"), name.into()]) else { return vec![] };
            if !plain {
                texture = patterned(s, &texture, "shield", item.base.as_deref().unwrap_or("white"), &item.patterns);
            }
            let pose = Affine::scale([1.0, -1.0, -1.0]);
            let mut b = Builder { texture, sheet: [64.0, 64.0], pose: &pose, out: vec![] };
            b.cube([0.0, 0.0], [-6.0, -11.0, -2.0], [12.0, 22.0, 1.0]);
            b.cube([26.0, 0.0], [-1.0, -3.0, -1.0], [2.0, 6.0, 6.0]);
            b.out
        }
        Kind::Conduit => {
            let pose = Affine::shift([8.0; 3]).then_inner(&Affine::scale([1.0, -1.0, -1.0]));
            let Some(mut b) = start(first(&["conduit/base".into()]), [32.0, 16.0], &pose) else { return vec![] };
            b.cube([0.0, 0.0], [-3.0; 3], [6.0; 3]);
            b.out
        }
        Kind::Pot => {
            let (base, side) = (first(&["decorated_pot/decorated_pot_base".into()]), first(&["decorated_pot/decorated_pot_side".into()]));
            let Some(mut b) = start(base, [32.0, 32.0], &Affine::ID) else { return vec![] };
            b.grown([0.0, 0.0], [4.0, 17.0, 4.0], [8.0, 3.0, 8.0], -0.1);
            b.grown([0.0, 5.0], [5.0, 16.0, 5.0], [6.0, 1.0, 6.0], 0.2);
            b.cube([-14.0, 13.0], [1.0, 16.0, 1.0], [14.0, 0.0, 14.0]);
            let mut out = b.out;
            if let Some(texture) = side {
                let uv = [[1.0, 0.0], [1.0, 16.0], [15.0, 16.0], [15.0, 0.0]].map(|c| c.map(|v| v / 16.0));
                let (a, z) = (1.0, 15.0);
                let sides: [([V3; 4], V3); 4] = [
                    ([[a, 16.0, z], [a, 0.0, z], [z, 0.0, z], [z, 16.0, z]], [0.0, 0.0, 1.0]),
                    ([[z, 16.0, a], [z, 0.0, a], [a, 0.0, a], [a, 16.0, a]], [0.0, 0.0, -1.0]),
                    ([[a, 16.0, a], [a, 0.0, a], [a, 0.0, z], [a, 16.0, z]], [-1.0, 0.0, 0.0]),
                    ([[z, 16.0, z], [z, 0.0, z], [z, 0.0, a], [z, 16.0, a]], [1.0, 0.0, 0.0]),
                ];
                out.extend(sides.map(|(at, normal)| Quad {
                    at,
                    uv,
                    normal,
                    texture: texture.clone(),
                    tint: [255; 3],
                    shaded: true,
                    both: false,
                }));
            }
            out
        }
        Kind::Trident => {
            let Some(mut b) = start(first(&["trident/trident".into(), "trident".into()]), [32.0, 32.0], &const { TRIDENT }) else {
                return vec![];
            };
            b.cube([0.0, 6.0], [-0.5, 2.0, -0.5], [1.0, 25.0, 1.0]);
            b.cube([4.0, 0.0], [-1.5, 0.0, -0.5], [3.0, 2.0, 1.0]);
            b.cube([4.0, 3.0], [-2.5, -3.0, -0.5], [1.0, 4.0, 1.0]);
            b.cube([0.0, 0.0], [-0.5, -4.0, -0.5], [1.0, 4.0, 1.0]);
            b.cube([4.0, 3.0], [1.5, -3.0, -0.5], [1.0, 4.0, 1.0]);
            b.out
        }
        Kind::Golem(name) => {
            let pose = Affine::shift([8.0, 0.0, 8.0]).then_inner(&Affine::turn(1, 180.0));
            let name = name.trim_start_matches("textures/entity/").trim_end_matches(".png").to_string();
            let Some(mut b) = start(first(&[name, "copper_golem/copper_golem".into()]), [64.0, 64.0], &pose) else { return vec![] };
            b.cube([0.0, 0.0], [-4.0, 8.0, -5.0], [8.0, 5.0, 10.0]);
            b.cube([37.0, 8.0], [-1.0, 11.0, -7.0], [2.0, 4.0, 2.0]);
            b.cube([37.0, 0.0], [-2.0, 1.0, -2.0], [4.0, 4.0, 4.0]);
            b.cube([56.0, 0.0], [-1.0, 5.0, -1.0], [2.0, 3.0, 2.0]);
            b.cube([0.0, 15.0], [-4.0, 13.0, -3.0], [8.0, 6.0, 6.0]);
            b.cube([36.0, 16.0], [-7.0, 13.0, -2.0], [3.0, 10.0, 4.0]);
            b.cube([50.0, 16.0], [4.0, 13.0, -2.0], [3.0, 10.0, 4.0]);
            b.cube([0.0, 27.0], [-4.0, 19.0, -2.0], [4.0, 5.0, 4.0]);
            b.cube([16.0, 27.0], [0.0, 19.0, -2.0], [4.0, 5.0, 4.0]);
            b.out
        }
        Kind::Head(kind) => head(s, kind),
    }
}

const SHULKER: Affine = Affine([[1.0, 0.0, 0.0, 8.0], [0.0, -1.0, 0.0, 0.0], [0.0, 0.0, -1.0, 8.0]]);
const TRIDENT: Affine = Affine([[1.0, 0.0, 0.0, 8.0], [0.0, -1.0, 0.0, 20.0], [0.0, 0.0, -1.0, 8.0]]);

fn head(s: &Scene, kind: &str) -> Vec<Quad> {
    let first = |names: &[&str]| names.iter().find_map(|n| s.texture(&format!("entity/{n}")));
    let pose = upright(0.0);
    let small = |texture: Option<Arc<RgbaImage>>, hat: bool| {
        let Some(texture) = texture else { return vec![] };
        let sheet = [64.0, if texture.height() * 2 == texture.width() { 32.0 } else { 64.0 }];
        let mut b = Builder { texture, sheet, pose: &pose, out: vec![] };
        b.cube([0.0, 0.0], [-4.0, -8.0, -4.0], [8.0; 3]);
        if hat {
            b.grown([32.0, 0.0], [-4.0, -8.0, -4.0], [8.0; 3], 0.25);
        }
        b.out
    };
    match kind {
        "skeleton" => small(first(&["skeleton/skeleton"]), false),
        "wither_skeleton" => small(first(&["skeleton/wither_skeleton"]), false),
        "creeper" => small(first(&["creeper/creeper"]), false),
        "zombie" => small(first(&["zombie/zombie"]), true),
        "player" => small(first(&["player/wide/steve", "steve"]), true),
        "piglin" => {
            let Some(texture) = first(&["piglin/piglin"]) else { return vec![] };
            let mut b = Builder { texture, sheet: [64.0, 64.0], pose: &pose, out: vec![] };
            b.cube([0.0, 0.0], [-5.0, -8.0, -4.0], [10.0, 8.0, 8.0]);
            b.cube([31.0, 1.0], [-2.0, -4.0, -5.0], [4.0, 4.0, 1.0]);
            b.cube([2.0, 4.0], [2.0, -2.0, -5.0], [1.0, 2.0, 1.0]);
            b.cube([2.0, 0.0], [-3.0, -2.0, -5.0], [1.0, 2.0, 1.0]);
            for (corner, x, turn) in [([51.0, 6.0], 4.5, -30.0), ([39.0, 6.0], -4.5, 30.0)] {
                let ear = pose.then_inner(&Affine::shift([x, -6.0, 0.0])).then_inner(&Affine::turn(2, turn));
                let mut e = Builder { texture: b.texture.clone(), sheet: b.sheet, pose: &ear, out: vec![] };
                e.cube(corner, [if x > 0.0 { 0.0 } else { -1.0 }, 0.0, -2.0], [1.0, 5.0, 4.0]);
                b.out.extend(e.out);
            }
            b.out
        }
        "dragon" => {
            let Some(texture) = first(&["enderdragon/dragon"]) else { return vec![] };
            let pose = pose.then_inner(&Affine::shift([0.0, -5.99, 0.0])).then_inner(&Affine::scale([0.75; 3]));
            let mut b = Builder { texture, sheet: [256.0, 256.0], pose: &pose, out: vec![] };
            b.cube([176.0, 44.0], [-6.0, -1.0, -24.0], [12.0, 5.0, 16.0]);
            b.cube([112.0, 30.0], [-8.0, -8.0, -10.0], [16.0, 16.0, 16.0]);
            b.cube([176.0, 65.0], [-6.0, 4.0, -24.0], [12.0, 4.0, 16.0]);
            for x in [-5.0, 3.0] {
                b.cube([0.0, 0.0], [x, -12.0, -4.0], [2.0, 4.0, 6.0]);
                b.cube([112.0, 0.0], [x, -3.0, -22.0], [2.0, 2.0, 4.0]);
            }
            b.out
        }
        _ => vec![],
    }
}

/// Paint a banner: the cloth in its colour, then each pattern in its own.
fn patterned(s: &Scene, plain: &Arc<RgbaImage>, folder: &str, color: &str, patterns: &[(String, String)]) -> Arc<RgbaImage> {
    let mut out = (**plain).clone();
    let base = [("base".to_string(), color.to_string())];
    for (pattern, color) in base.iter().chain(patterns.iter().take(16)) {
        let (ns, name) = split(pattern);
        let Some(mask) = s.texture(&format!("{ns}:entity/{folder}/{name}")) else { continue };
        let [r, g, b] = tint::dye(color);
        for (x, y, p) in out.enumerate_pixels_mut() {
            let Rgba([mr, mg, mb, ma]) = *mask.get_pixel(x * mask.width() / plain.width(), y * mask.height() / plain.height());
            let a = u32::from(ma);
            let mix = |under: u8, m: u8, c: u8| ((u32::from(m) * u32::from(c) / 255 * a + u32::from(under) * (255 - a)) / 255) as u8;
            *p = Rgba([mix(p.0[0], mr, r), mix(p.0[1], mg, g), mix(p.0[2], mb, b), p.0[3].max(ma)]);
        }
    }
    Arc::new(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_old_versions_lead_to_a_shape() {
        assert_eq!(Kind::of_name("light_blue_shulker_box"), Some(Kind::Shulker("shulker_light_blue".into())));
        assert_eq!(Kind::of_name("wither_skeleton_skull"), Some(Kind::Head("wither_skeleton".into())));
        assert_eq!(Kind::of_name("red_bed"), Some(Kind::Bed("red".into())));
        assert_eq!(Kind::of_name("apple"), None);
    }
}
