//! Skin pictures: validation, the old 64x32 format, arm width, overlay parts and flat previews.
//!
//! Coordinates come from the player model of the game (docs/research, section 2.3).

use crate::records::SkinVariant;
use image::imageops::{FilterType, resize};
use image::{ImageFormat, ImageReader, Rgba, RgbaImage};
use pumice_base::prelude::*;
use std::io::Cursor;

const CLEAR: Rgba<u8> = Rgba([0, 0, 0, 0]);
/// A skin of the right dimensions never comes close to this.
pub const MAX_FILE: u64 = 4 * 1024 * 1024;

/// x, y, width, height.
type Rect = (u32, u32, u32, u32);

/// One box of the player model: texture corner of the base, of the overlay, and its size.
#[derive(Clone, Copy)]
struct Part {
    base: (u32, u32),
    overlay: (u32, u32),
    w: u32,
    h: u32,
    d: u32,
}

const HEAD: Part = Part { base: (0, 0), overlay: (32, 0), w: 8, h: 8, d: 8 };
const BODY: Part = Part { base: (16, 16), overlay: (16, 32), w: 8, h: 12, d: 4 };
const RIGHT_ARM: Part = Part { base: (40, 16), overlay: (40, 32), w: 4, h: 12, d: 4 };
const LEFT_ARM: Part = Part { base: (32, 48), overlay: (48, 48), w: 4, h: 12, d: 4 };
const RIGHT_LEG: Part = Part { base: (0, 16), overlay: (0, 32), w: 4, h: 12, d: 4 };
const LEFT_LEG: Part = Part { base: (16, 48), overlay: (0, 48), w: 4, h: 12, d: 4 };

/// Top, bottom, right, front, left, back.
fn faces((u, v): (u32, u32), w: u32, h: u32, d: u32) -> [Rect; 6] {
    [
        (u + d, v, w, d),
        (u + d + w, v, w, d),
        (u, v + d, d, h),
        (u + d, v + d, w, h),
        (u + d + w, v + d, d, h),
        (u + 2 * d + w, v + d, w, h),
    ]
}

fn arm(p: Part, variant: SkinVariant) -> Part {
    Part { w: if variant == SkinVariant::Slim { 3 } else { 4 }, ..p }
}

/// Outer parts of a skin. `true` keeps the part, `false` removes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Layers {
    pub hat: bool,
    pub jacket: bool,
    pub left_sleeve: bool,
    pub right_sleeve: bool,
    pub left_pants: bool,
    pub right_pants: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self::ALL
    }
}

impl Layers {
    pub const ALL: Self =
        Self { hat: true, jacket: true, left_sleeve: true, right_sleeve: true, left_pants: true, right_pants: true };

    fn parts(self) -> [(bool, Part); 6] {
        [
            (self.hat, HEAD),
            (self.jacket, BODY),
            (self.left_sleeve, LEFT_ARM),
            (self.right_sleeve, RIGHT_ARM),
            (self.left_pants, LEFT_LEG),
            (self.right_pants, RIGHT_LEG),
        ]
    }
}

/// Read a skin file. The result is always 64x64.
pub fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let not_png = || {
        Error::invalid("This is not a PNG picture")
            .key("error.skins.notPng")
            .hint("Skins are PNG files of 64x64 pixels.")
    };
    let reader = || ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    // Dimensions first: they are in the header, so a picture bomb is never unpacked.
    let (w, h) = reader().into_dimensions().map_err(|_| not_png())?;
    match (w, h) {
        (64, 64) | (64, 32) => {}
        (w, h) if w > 64 && w.is_multiple_of(64) && (h == w || h * 2 == w) => {
            return Err(Error::unsupported(format!("This is an HD skin ({w}x{h}), which Minecraft does not support"))
                .key("error.skins.hd")
                .hint("The game and its servers only accept 64x64. HD skins need a mod, and only players with that mod see them."));
        }
        _ => {
            return Err(Error::invalid(format!("A skin has 64x64 pixels, this picture has {w}x{h}"))
                .key("error.skins.size")
                .hint("Export it as 64x64, or 64x32 for the old format."));
        }
    }
    let image = reader()
        .decode()
        .map_err(|_| Error::corrupt("The skin file is damaged").key("error.skins.damaged"))?
        .to_rgba8();
    Ok(if h == 32 { from_legacy(&image) } else { image })
}

pub fn encode(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| Error::internal(format!("Writing the picture failed: {e}")))?;
    Ok(out.into_inner())
}

/// The conversion that the game applies to 64x32 skins: the left limbs become mirrored copies.
fn from_legacy(old: &RgbaImage) -> RgbaImage {
    let mut new = RgbaImage::new(64, 64);
    for (x, y, p) in old.enumerate_pixels() {
        new.put_pixel(x, y, *p);
    }
    for ((x, y, w, h), (dx, dy)) in [
        ((4, 16, 4, 4), (20, 48)),
        ((8, 16, 4, 4), (24, 48)),
        ((0, 20, 4, 12), (24, 52)),
        ((4, 20, 4, 12), (20, 52)),
        ((8, 20, 4, 12), (16, 52)),
        ((12, 20, 4, 12), (28, 52)),
        ((44, 16, 4, 4), (36, 48)),
        ((48, 16, 4, 4), (40, 48)),
        ((40, 20, 4, 12), (40, 52)),
        ((44, 20, 4, 12), (36, 52)),
        ((48, 20, 4, 12), (32, 52)),
        ((52, 20, 4, 12), (44, 52)),
    ] {
        for i in 0..w {
            for j in 0..h {
                new.put_pixel(dx + w - 1 - i, dy + j, *old.get_pixel(x + i, y + j));
            }
        }
    }
    // Old editors could not save transparency. A fully opaque hat area is an empty one, not a box.
    if pixels((32, 0, 32, 32)).all(|(x, y)| old.get_pixel(x, y)[3] >= 128) {
        fill(&mut new, (32, 0, 32, 16), CLEAR);
    }
    force_opaque(&mut new);
    new
}

/// The base layer has no transparency in the game. Resource pack textures skip that step, and
/// previews should show what the player will see.
pub fn force_opaque(image: &mut RgbaImage) {
    for (x, y) in pixels((0, 0, 32, 16)).chain(pixels((0, 16, 64, 16))).chain(pixels((16, 48, 32, 16))) {
        image.get_pixel_mut(x, y)[3] = 255;
    }
}

fn pixels((x, y, w, h): Rect) -> impl Iterator<Item = (u32, u32)> {
    (y..y + h).flat_map(move |j| (x..x + w).map(move |i| (i, j)))
}

fn fill(image: &mut RgbaImage, r: Rect, color: Rgba<u8>) {
    for (x, y) in pixels(r) {
        image.put_pixel(x, y, color);
    }
}

/// Three pixel arms leave strips of the texture unused. Skins drawn for them leave the strips
/// transparent, or filled with plain black or white by some editors.
pub fn detect_variant(image: &RgbaImage) -> SkinVariant {
    const UNUSED: [Rect; 4] = [(50, 16, 2, 4), (54, 20, 2, 12), (42, 48, 2, 4), (46, 52, 2, 12)];
    let strip = || UNUSED.into_iter().flat_map(pixels).map(|(x, y)| *image.get_pixel(x, y));
    let clear = strip().filter(|p| p[3] < 128).count();
    let plain = |v: u8| strip().all(|p| p.0 == [v, v, v, 255]);
    if clear * 2 > strip().count() || plain(0) || plain(255) { SkinVariant::Slim } else { SkinVariant::Classic }
}

/// Which outer parts have something drawn on them.
pub fn used_layers(image: &RgbaImage) -> Layers {
    let used = |p: Part| {
        faces(p.overlay, p.w, p.h, p.d).into_iter().flat_map(pixels).any(|(x, y)| image.get_pixel(x, y)[3] > 0)
    };
    Layers {
        hat: used(HEAD),
        jacket: used(BODY),
        left_sleeve: used(LEFT_ARM),
        right_sleeve: used(RIGHT_ARM),
        left_pants: used(LEFT_LEG),
        right_pants: used(RIGHT_LEG),
    }
}

/// A copy without the parts that are switched off.
pub fn with_layers(image: &RgbaImage, layers: Layers) -> RgbaImage {
    let mut out = image.clone();
    for (keep, p) in layers.parts() {
        if !keep {
            // Every part has a box of its own in the texture, corners included.
            fill(&mut out, (p.overlay.0, p.overlay.1, 2 * (p.w + p.d), p.h + p.d), CLEAR);
        }
    }
    out
}

/// Redraw the arms for the other model. The side faces stay as they are; front, back, top and
/// bottom lose their third column or get it twice.
pub fn convert_arms(image: &RgbaImage, from: SkinVariant, to: SkinVariant) -> RgbaImage {
    if from == to {
        return image.clone();
    }
    let columns: &[u32] = if to == SkinVariant::Slim { &[0, 1, 3] } else { &[0, 1, 1, 2] };
    let mut out = image.clone();
    for p in [RIGHT_ARM, LEFT_ARM] {
        let (old, new) = (arm(p, from), arm(p, to));
        for corner in [p.base, p.overlay] {
            fill(&mut out, (corner.0, corner.1, 16, 16), CLEAR);
            let pairs = faces(corner, old.w, old.h, old.d).into_iter().zip(faces(corner, new.w, new.h, new.d));
            for ((sx, sy, sw, _), (dx, dy, dw, dh)) in pairs {
                for (i, j) in pixels((0, 0, dw, dh)) {
                    let column = if sw == dw { i } else { columns[i as usize] };
                    out.put_pixel(dx + i, dy + j, *image.get_pixel(sx + column, sy + j));
                }
            }
        }
    }
    out
}

/// The 64x32 texture of game versions before 1.8, which have no separate left limbs.
pub fn to_legacy(image: &RgbaImage) -> RgbaImage {
    image::imageops::crop_imm(image, 0, 0, 64, 32).to_image()
}

/// Draw the front of a part: base first, overlay on top.
fn stamp(out: &mut RgbaImage, skin: &RgbaImage, p: Part, at: (u32, u32)) {
    for (corner, base) in [(p.base, true), (p.overlay, false)] {
        let (sx, sy, w, h) = faces(corner, p.w, p.h, p.d)[3];
        for (i, j) in pixels((0, 0, w, h)) {
            let mut top = *skin.get_pixel(sx + i, sy + j);
            let below = out.get_pixel_mut(at.0 + i, at.1 + j);
            if base {
                top[3] = 255;
                *below = top;
            } else {
                let a = u32::from(top[3]);
                for c in 0..3 {
                    below[c] = ((u32::from(top[c]) * a + u32::from(below[c]) * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}

/// Square picture of the face with the hat, `size` pixels wide.
pub fn head(skin: &RgbaImage, size: u32) -> RgbaImage {
    let mut out = RgbaImage::new(8, 8);
    stamp(&mut out, skin, HEAD, (0, 0));
    resize(&out, size, size, FilterType::Nearest)
}

/// Front view of the whole player, `height` pixels high and half as wide.
pub fn body(skin: &RgbaImage, variant: SkinVariant, height: u32) -> RgbaImage {
    let mut out = RgbaImage::new(16, 32);
    let (right, left) = (arm(RIGHT_ARM, variant), arm(LEFT_ARM, variant));
    for (part, at) in [
        (HEAD, (4, 0)),
        (BODY, (4, 8)),
        // The right arm of the player is on the left of the picture.
        (right, (4 - right.w, 8)),
        (left, (12, 8)),
        (RIGHT_LEG, (4, 20)),
        (LEFT_LEG, (8, 20)),
    ] {
        stamp(&mut out, skin, part, at);
    }
    resize(&out, (height / 2).max(1), height, FilterType::Nearest)
}

/// A plain original skin for players without a known one, always the same for the same UUID.
pub fn generated(uuid: uuid::Uuid) -> RgbaImage {
    use sha1::{Digest, Sha1};
    const SKIN: [[u8; 3]; 6] =
        [[244, 208, 177], [226, 178, 138], [198, 142, 100], [160, 107, 72], [118, 76, 51], [84, 54, 40]];
    const HAIR: [[u8; 3]; 7] =
        [[38, 32, 34], [74, 50, 36], [122, 80, 46], [181, 131, 68], [156, 70, 40], [120, 122, 130], [66, 72, 104]];
    const EYES: [[u8; 3]; 5] = [[52, 84, 140], [58, 110, 78], [88, 60, 40], [44, 48, 58], [104, 74, 130]];
    const TOP: [[u8; 3]; 8] = [
        [186, 84, 60],
        [64, 118, 134],
        [92, 126, 72],
        [204, 156, 70],
        [122, 90, 150],
        [78, 88, 110],
        [170, 88, 118],
        [86, 82, 80],
    ];
    const LEGS: [[u8; 3]; 5] = [[52, 60, 86], [70, 62, 58], [44, 72, 74], [92, 78, 62], [40, 40, 48]];

    let h = Sha1::digest(uuid.as_bytes());
    let rgb = |c: [u8; 3]| Rgba([c[0], c[1], c[2], 255]);
    let darker = |c: [u8; 3]| rgb(c.map(|v| (u16::from(v) * 4 / 5) as u8));
    let (skin, hair) = (SKIN[h[0] as usize % SKIN.len()], HAIR[h[1] as usize % HAIR.len()]);
    let (eyes, top, legs) =
        (EYES[h[2] as usize % EYES.len()], TOP[h[3] as usize % TOP.len()], LEGS[h[4] as usize % LEGS.len()]);

    let mut out = RgbaImage::new(64, 64);
    let mut paint = |p: Part, c: [u8; 3]| {
        for (i, f) in faces(p.base, p.w, p.h, p.d).into_iter().enumerate() {
            // Sides and bottom a little darker, so that the 3D view has edges.
            fill(&mut out, f, if matches!(i, 1 | 2 | 4) { darker(c) } else { rgb(c) });
        }
    };
    paint(HEAD, skin);
    paint(BODY, top);
    for p in [LEFT_ARM, RIGHT_ARM] {
        paint(p, top);
    }
    for p in [LEFT_LEG, RIGHT_LEG] {
        paint(p, legs);
    }

    // Hands and shoes.
    for p in [LEFT_ARM, RIGHT_ARM] {
        fill(&mut out, (p.base.0, p.base.1 + 12, 16, 4), rgb(skin));
        fill(&mut out, (p.base.0 + 8, p.base.1, 4, 4), rgb(skin));
    }
    for p in [LEFT_LEG, RIGHT_LEG] {
        fill(&mut out, (p.base.0, p.base.1 + 14, 16, 2), darker(legs));
    }
    // Hair: top, back, and as far down the sides as the UUID says.
    let side = 3 + u32::from(h[5] % 4);
    fill(&mut out, (8, 0, 8, 8), rgb(hair));
    for x in [0, 16] {
        fill(&mut out, (x, 8, 8, side), darker(hair));
    }
    fill(&mut out, (24, 8, 8, side + 1), rgb(hair));
    let fringe = 1 + u32::from(h[6] % 2);
    fill(&mut out, (8, 8, 8, fringe), rgb(hair));
    for x in [8, 15] {
        fill(&mut out, (x, 8, 1, side), rgb(hair));
    }
    // Face: two tall eyes and a mouth.
    for x in [10, 13] {
        fill(&mut out, (x, 12, 1, 2), rgb(eyes));
    }
    let mouth = 1 + u32::from(h[7] % 2);
    fill(&mut out, (12 - mouth, 15, 2 * mouth, 1), darker(skin));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);

    /// Every pixel has its own colour, so any misplaced copy is noticed.
    pub fn numbered(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8 * 3 + 1, y as u8 * 3 + 1, 77, 255]))
    }

    pub fn slim_skin() -> RgbaImage {
        let mut i = numbered(64, 64);
        for r in [(50, 16, 2, 4), (54, 20, 2, 12), (42, 48, 2, 4), (46, 52, 2, 12)] {
            fill(&mut i, r, CLEAR);
        }
        i
    }

    #[test]
    fn dimensions_are_checked() {
        assert!(decode(&encode(&numbered(64, 64)).unwrap()).is_ok());
        let e = decode(&encode(&RgbaImage::new(128, 128)).unwrap()).unwrap_err();
        assert_eq!((e.code, e.key.as_deref()), (ErrorCode::Unsupported, Some("error.skins.hd")));
        for (w, h) in [(64, 63), (32, 32), (100, 100), (1, 1)] {
            assert_eq!(
                decode(&encode(&RgbaImage::new(w, h)).unwrap()).unwrap_err().key.as_deref(),
                Some("error.skins.size")
            );
        }
        assert_eq!(decode(b"GIF89a").unwrap_err().key.as_deref(), Some("error.skins.notPng"));
        let mut cut = encode(&numbered(64, 64)).unwrap();
        cut.truncate(cut.len() / 2);
        assert_eq!(decode(&cut).unwrap_err().code, ErrorCode::Corrupt);
    }

    #[test]
    fn legacy_skins_are_mirrored() {
        let mut old = numbered(64, 32);
        old.put_pixel(40, 0, CLEAR);
        let new = decode(&encode(&old).unwrap()).unwrap();
        assert_eq!(new.dimensions(), (64, 64));
        // Front of the right leg -> front of the left leg, mirrored.
        assert_eq!(new.get_pixel(20, 52), old.get_pixel(7, 20));
        assert_eq!(new.get_pixel(23, 63), old.get_pixel(4, 31));
        // Outer side of the right arm -> outer side of the left arm.
        assert_eq!(new.get_pixel(40, 52), old.get_pixel(43, 20));
        assert_eq!(new.get_pixel(47, 63), old.get_pixel(52, 31));
        // One transparent pixel means that the hat was drawn on purpose.
        assert_eq!(new.get_pixel(41, 9), old.get_pixel(41, 9));
        assert_eq!(new.get_pixel(5, 40), &CLEAR, "the new overlay areas are empty");
        assert_eq!(detect_variant(&new), SkinVariant::Classic);

        let boxed = decode(&encode(&numbered(64, 32)).unwrap()).unwrap();
        assert_eq!(boxed.get_pixel(41, 9), &CLEAR, "an opaque hat area is not a hat");
        assert_eq!(boxed.get_pixel(44, 20)[3], 255, "the arm next to it stays");
    }

    #[test]
    fn slim_is_detected() {
        assert_eq!(detect_variant(&numbered(64, 64)), SkinVariant::Classic);
        assert_eq!(detect_variant(&slim_skin()), SkinVariant::Slim);
        let mut black = numbered(64, 64);
        for r in [(50, 16, 2, 4), (54, 20, 2, 12), (42, 48, 2, 4), (46, 52, 2, 12)] {
            fill(&mut black, r, Rgba([0, 0, 0, 255]));
        }
        assert_eq!(detect_variant(&black), SkinVariant::Slim);
        let mut hole = numbered(64, 64);
        hole.put_pixel(54, 25, CLEAR);
        assert_eq!(detect_variant(&hole), SkinVariant::Classic, "one stray pixel is not enough");
    }

    #[test]
    fn layers_remove_only_their_part() {
        let s = numbered(64, 64);
        assert_eq!(with_layers(&s, Layers::ALL), s);
        let out = with_layers(&s, Layers { hat: false, left_sleeve: false, ..Layers::ALL });
        let changed: Vec<_> =
            pixels((0, 0, 64, 64)).filter(|&(x, y)| s.get_pixel(x, y) != out.get_pixel(x, y)).collect();
        assert!(changed.iter().all(|&(x, y)| (x >= 32 && y < 16) || (x >= 48 && y >= 48)));
        assert_eq!(changed.len(), 32 * 16 + 16 * 16);
        assert_eq!(used_layers(&out), Layers { hat: false, left_sleeve: false, ..Layers::ALL });
    }

    #[test]
    fn arms_convert_both_ways() {
        let wide = numbered(64, 64);
        let slim = convert_arms(&wide, SkinVariant::Classic, SkinVariant::Slim);
        assert_eq!(detect_variant(&slim), SkinVariant::Slim);
        // Front: columns 0, 1, 3. Left side moves one pixel. The back starts at 51.
        assert_eq!(slim.get_pixel(44, 20), wide.get_pixel(44, 20));
        assert_eq!(slim.get_pixel(46, 20), wide.get_pixel(47, 20));
        assert_eq!(slim.get_pixel(47, 20), wide.get_pixel(48, 20));
        assert_eq!(slim.get_pixel(51, 20), wide.get_pixel(52, 20));
        assert_eq!(slim.get_pixel(20, 20), wide.get_pixel(20, 20), "other parts are untouched");
        let back = convert_arms(&slim, SkinVariant::Slim, SkinVariant::Classic);
        assert_eq!(detect_variant(&back), SkinVariant::Classic);
        assert_eq!(back.get_pixel(47, 20), wide.get_pixel(47, 20));
    }

    #[test]
    fn previews() {
        let mut s = RgbaImage::new(64, 64);
        fill(&mut s, (8, 8, 8, 8), RED);
        s.put_pixel(40, 8, Rgba([0, 0, 200, 255]));
        s.put_pixel(41, 8, Rgba([0, 0, 200, 0]));
        let h = head(&s, 64);
        assert_eq!(h.dimensions(), (64, 64));
        assert_eq!(h.get_pixel(7, 7), &Rgba([0, 0, 200, 255]), "hat over face, sharp edges");
        assert_eq!(h.get_pixel(8, 0), &RED);
        let b = body(&s, SkinVariant::Slim, 128);
        assert_eq!(b.dimensions(), (64, 128));
        assert_eq!(b.get_pixel(0, 40), &CLEAR, "slim arms leave a column free");
        assert_eq!(b.get_pixel(4, 40)[3], 255);
        assert_eq!(b.get_pixel(20, 4), &RED);
    }

    #[test]
    fn generated_skins_are_stable_and_different() {
        let id = |n: u128| uuid::Uuid::from_u128(n);
        assert_eq!(generated(id(1)), generated(id(1)));
        assert_ne!(head(&generated(id(1)), 8), head(&generated(id(2)), 8));
        assert_eq!(generated(id(1)).get_pixel(10, 10)[3], 255);
    }
}
