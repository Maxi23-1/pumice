//! People of our own, for players whose skin cannot be known. Always the same one for the same UUID.

use crate::pixels::{ARMS, BODY, HEAD, LEGS, Part, arm, faces};
use crate::records::SkinVariant;
use image::{Rgba, RgbaImage};

type Rgb = [u8; 3];

/// Skin and what goes with it: lips.
const SKIN: [(Rgb, Rgb); 6] = [
    ([240, 200, 170], [205, 132, 115]),
    ([225, 178, 140], [186, 116, 94]),
    ([200, 148, 108], [160, 96, 76]),
    ([165, 113, 78], [126, 74, 58]),
    ([126, 83, 57], [92, 52, 42]),
    ([94, 62, 45], [66, 38, 32]),
];
const HAIR: [Rgb; 6] = [[42, 34, 34], [74, 50, 36], [112, 72, 42], [196, 150, 84], [150, 70, 38], [92, 58, 40]];
const EYES: [Rgb; 4] = [[62, 100, 160], [64, 116, 80], [92, 60, 38], [60, 66, 80]];
const TOP: [Rgb; 8] =
    [[178, 74, 62], [58, 122, 148], [92, 134, 78], [214, 158, 70], [118, 96, 158], [70, 84, 116], [196, 108, 84], [72, 140, 128]];
const TROUSERS: [Rgb; 4] = [[62, 74, 112], [84, 74, 66], [58, 62, 72], [104, 92, 72]];
const SHOES: [Rgb; 3] = [[74, 54, 42], [56, 56, 62], [140, 72, 60]];
const WHITE: Rgb = [232, 230, 224];

#[derive(Clone, Copy, PartialEq)]
enum Clothes {
    Shirt,
    Hoodie,
    Jacket,
}

fn times(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (f32::from(v) * k).clamp(0.0, 255.0) as u8)
}

/// Paint one box of the body. `colour` gets the face (top, bottom, right, front, left, back) and the pixel in it.
fn paint(out: &mut RgbaImage, p: Part, colour: impl Fn(usize, u32, u32) -> Rgb) {
    for (n, (x, y, w, h)) in faces(p.base, p.w, p.h, p.d).into_iter().enumerate() {
        for j in 0..h {
            for i in 0..w {
                // A little unevenness makes cloth and hair of what would be flat colour.
                let grain = [0.0, 0.035, -0.035, 0.015, -0.015][((x + i) * 7 + (y + j) * 13 + (i * j) % 5) as usize % 5];
                let light = [1.05, 0.8, 0.93, 1.0, 0.93, 0.96][n];
                let c = times(colour(n, i, j), light + grain);
                out.put_pixel(x + i, y + j, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
}

pub fn draw(uuid: uuid::Uuid, variant: SkinVariant) -> RgbaImage {
    use sha1::{Digest, Sha1};
    let h = Sha1::digest(uuid.as_bytes());
    let of = |i: usize, n: usize| h[i] as usize % n;
    let ((skin, lips), eyes, top) = (SKIN[of(0, 6)], EYES[of(2, 4)], TOP[of(3, 8)]);
    // Fair hair does not come with every skin.
    let hair = HAIR[of(1, if of(0, 6) > 2 { 3 } else { 6 })];
    let (trousers, shoes) = (TROUSERS[of(4, 4)], SHOES[of(5, 3)]);
    let long = h[6] % 2 == 1;
    let side_parting = h[7] % 2 == 1;
    let clothes = [Clothes::Shirt, Clothes::Hoodie, Clothes::Jacket][of(8, 3)];
    let mut out = RgbaImage::new(64, 64);

    paint(&mut out, HEAD, |face, i, j| match face {
        0 => hair,
        1 => skin,
        3 => {
            let edge = i == 0 || i == 7;
            let fringe = if side_parting { i < 5 } else { !(2..=5).contains(&i) };
            match (i, j) {
                (_, 0) => hair,
                (_, 1) if fringe => hair,
                _ if edge && j < if long { 7 } else { 3 } => hair,
                (1 | 6, 4) => WHITE,
                (2 | 5, 4) => eyes,
                (1 | 2 | 5 | 6, 3) => times(skin, 0.86),
                (3 | 4, 5) => times(skin, 0.9),
                (3 | 4, 6) => lips,
                _ => skin,
            }
        }
        // The right side meets the face at its last column, the left side at its first.
        2 | 4 => {
            let from_face = if face == 2 { 7 - i } else { i };
            let down = if long { 8 } else { 3 + from_face.min(6) / 2 };
            if j < down && !(long && j > 6 && from_face < 2) { hair } else { skin }
        }
        _ if long || j < 7 => hair,
        _ => skin,
    });

    paint(&mut out, BODY, |face, i, j| {
        let front = face == 3;
        let belt = j == 11 && face > 1;
        match clothes {
            _ if face == 5 && long && j < 3 && (1..7).contains(&i) => hair,
            _ if face == 0 => times(top, 0.95),
            _ if belt => times(trousers, 0.75),
            _ if front && j == 0 && (i == 3 || i == 4) => skin,
            Clothes::Hoodie if front && (1..3).contains(&j) && (i == 2 || i == 5) => WHITE,
            Clothes::Hoodie if front && (7..10).contains(&j) && (2..6).contains(&i) => times(top, 0.84),
            Clothes::Jacket if front && (3..5).contains(&i) => WHITE,
            Clothes::Jacket if front && (i == 2 || i == 5) => times(top, 0.84),
            Clothes::Shirt if (4..6).contains(&j) => times(top, 1.22),
            _ => top,
        }
    });

    for p in ARMS {
        paint(&mut out, arm(p, variant), |face, _, j| {
            let sleeve = if clothes == Clothes::Shirt { 4 } else { 9 };
            match face {
                0 => top,
                1 => skin,
                _ if j < sleeve - 1 => top,
                _ if j < sleeve => times(top, 0.84),
                _ => skin,
            }
        });
    }
    for p in LEGS {
        paint(&mut out, p, |face, _, j| match face {
            0 => trousers,
            1 => times(shoes, 0.8),
            _ if j < 9 => trousers,
            _ if j < 11 => shoes,
            _ => times(shoes, 0.7),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::{detect_variant, head};

    #[test]
    fn people_are_stable_and_different() {
        let id = uuid::Uuid::from_u128;
        assert_eq!(draw(id(1), SkinVariant::Classic), draw(id(1), SkinVariant::Classic));
        assert_ne!(head(&draw(id(1), SkinVariant::Classic), 8), head(&draw(id(2), SkinVariant::Classic), 8));
        for v in [SkinVariant::Classic, SkinVariant::Slim] {
            assert_eq!(detect_variant(&draw(id(3), v)), v);
        }
    }
}
