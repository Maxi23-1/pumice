//! A small software renderer: textured quads, seen from the front without perspective, which is
//! how the inventory of the game shows items.

use image::{Rgba, RgbaImage};
use std::sync::Arc;

pub type V3 = [f32; 3];

/// A rotation, a size and a move, in that order.
#[derive(Debug, Clone, Copy)]
pub struct Affine(pub [[f32; 4]; 3]);

impl Affine {
    pub const ID: Self = Self([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    pub fn shift(v: V3) -> Self {
        let mut m = Self::ID;
        (0..3).for_each(|i| m.0[i][3] = v[i]);
        m
    }
    pub fn scale(v: V3) -> Self {
        let mut m = Self::ID;
        (0..3).for_each(|i| m.0[i][i] = v[i]);
        m
    }
    /// Turn around one axis (0 is x), in degrees.
    pub fn turn(axis: usize, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut m = Self::ID;
        (m.0[a][a], m.0[a][b], m.0[b][a], m.0[b][b]) = (c, -s, s, c);
        m
    }
    /// Around x, y and z, written like the game does: z acts first.
    pub fn turns(v: V3) -> Self {
        Self::turn(0, v[0]).then_inner(&Self::turn(1, v[1])).then_inner(&Self::turn(2, v[2]))
    }
    /// From the quaternion `x, y, z, w`.
    pub fn quaternion([x, y, z, w]: [f32; 4]) -> Self {
        let n = (x * x + y * y + z * z + w * w).sqrt().max(1e-6);
        let (x, y, z, w) = (x / n, y / n, z / n, w / n);
        Self([
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w), 0.0],
            [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w), 0.0],
            [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y), 0.0],
        ])
    }
    /// `self` after `inner`.
    pub fn then_inner(&self, inner: &Self) -> Self {
        let mut out = [[0.0; 4]; 3];
        for (r, row) in out.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.0[r][k] * inner.0[k][c]).sum::<f32>() + if c == 3 { self.0[r][3] } else { 0.0 };
            }
        }
        Self(out)
    }
    /// The same transformation around another point.
    pub fn around(self, p: V3) -> Self {
        Self::shift(p).then_inner(&self).then_inner(&Self::shift(p.map(|v| -v)))
    }
    pub fn point(&self, p: V3) -> V3 {
        self.0.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }
    pub fn direction(&self, p: V3) -> V3 {
        let v = self.0.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2]);
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
        v.map(|x| x / n)
    }
}

/// A textured quad in the space of a block, which goes from 0 to 16.
#[derive(Clone)]
pub struct Quad {
    pub at: [V3; 4],
    /// Places in the texture, from 0 to 1.
    pub uv: [[f32; 2]; 4],
    pub normal: V3,
    pub texture: Arc<RgbaImage>,
    pub tint: [u8; 3],
    /// Darker on the sides, like blocks. Flat items are always fully lit.
    pub shaded: bool,
    /// Visible from behind as well.
    pub both: bool,
}

impl Quad {
    pub fn apply(mut self, m: &Affine) -> Self {
        self.at = self.at.map(|p| m.point(p));
        self.normal = m.direction(self.normal);
        self
    }
}

/// How bright a side is. One light from the front, above and slightly to the left gives the three
/// visible sides of a block the brightness they have in an inventory: 1.0, 0.8 and 0.6.
fn light(n: V3) -> f32 {
    (0.4 + 0.6 * (-0.236 * n[0] + 0.512 * n[1] + 1.113 * n[2]).max(0.0)).min(1.0)
}

/// Draw quads whose coordinates are pixels of a slot (16 by 16, y up) onto a square image.
pub fn draw(quads: &[Quad], size: u32) -> RgbaImage {
    let fine = match size {
        0..=48 => 4,
        49..=96 => 3,
        _ => 2,
    };
    let n = (size * fine) as usize;
    let mut depth = vec![f32::NEG_INFINITY; n * n];
    let mut color = vec![[0f32; 4]; n * n];
    // Glass and slime are drawn after everything that hides what is behind it.
    let mut clear: Vec<(usize, f32, [f32; 4])> = Vec::new();
    let scale = n as f32 / 16.0;
    for q in quads {
        if q.normal[2] <= 1e-4 && !q.both {
            continue;
        }
        let p = q.at.map(|v| [v[0] * scale, (16.0 - v[1]) * scale, v[2]]);
        let bright = if q.shaded { light(q.normal) } else { 1.0 };
        let tint = q.tint.map(|c| f32::from(c) / 255.0 * bright);
        let (tw, th) = q.texture.dimensions();
        if tw == 0 || th == 0 {
            continue;
        }
        for (second, t) in [[0, 1, 2], [0, 2, 3]].into_iter().enumerate() {
            let [a, b, c] = t.map(|i| p[i]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let span = |k: usize| {
                let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
                (lo.floor().max(0.0) as usize, (hi.ceil().max(0.0) as usize).min(n))
            };
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let wb = ((px - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (py - a[1])) / area;
                    let wc = ((b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1])) / area;
                    let wa = 1.0 - wb - wc;
                    // The line both halves share belongs to the first, or glass would be darker there.
                    if wa < -1e-5 || wb < -1e-5 || wc < if second == 1 { 1e-5 } else { -1e-5 } {
                        continue;
                    }
                    let mix = |k: usize| wa * q.uv[t[0]][k] + wb * q.uv[t[1]][k] + wc * q.uv[t[2]][k];
                    let pick = |v: f32, max: u32| ((v * max as f32).max(0.0) as u32).min(max - 1);
                    let Rgba(texel) = *q.texture.get_pixel(pick(mix(0), tw), pick(mix(1), th));
                    // The game drops almost invisible pixels as well.
                    if texel[3] < 26 {
                        continue;
                    }
                    let z = wa * a[2] + wb * b[2] + wc * c[2];
                    let at = y * n + x;
                    let c = [0, 1, 2].map(|i| f32::from(texel[i]) / 255.0 * tint[i]);
                    if texel[3] >= 250 {
                        // Later quads win where two lie on each other, such as the overlay of grass.
                        if z >= depth[at] - 1e-4 {
                            depth[at] = z.max(depth[at]);
                            color[at] = [c[0], c[1], c[2], 1.0];
                        }
                    } else {
                        clear.push((at, z, [c[0], c[1], c[2], f32::from(texel[3]) / 255.0]));
                    }
                }
            }
        }
    }
    clear.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (at, z, [r, g, b, a]) in clear {
        if z < depth[at] {
            continue;
        }
        let under = color[at];
        let alpha = a + under[3] * (1.0 - a);
        let mix = |top: f32, low: f32| (top * a + low * under[3] * (1.0 - a)) / alpha;
        color[at] = [mix(r, under[0]), mix(g, under[1]), mix(b, under[2]), alpha];
    }
    let fine = fine as usize;
    RgbaImage::from_fn(size, size, |x, y| {
        let mut sum = [0f32; 4];
        for dy in 0..fine {
            for dx in 0..fine {
                let [r, g, b, a] = color[(y as usize * fine + dy) * n + x as usize * fine + dx];
                sum = [sum[0] + r * a, sum[1] + g * a, sum[2] + b * a, sum[3] + a];
            }
        }
        let a = sum[3];
        let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        if a <= 0.0 { Rgba([0; 4]) } else { Rgba([byte(sum[0] / a), byte(sum[1] / a), byte(sum[2] / a), byte(a / (fine * fine) as f32)]) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(color: [u8; 4], z: f32) -> Quad {
        Quad {
            at: [[0.0, 16.0, z], [0.0, 0.0, z], [16.0, 0.0, z], [16.0, 16.0, z]],
            uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
            normal: [0.0, 0.0, 1.0],
            texture: Arc::new(RgbaImage::from_fn(16, 16, |x, y| Rgba(if (x, y) == (3, 0) { [1, 2, 3, 255] } else { color }))),
            tint: [255; 3],
            shaded: false,
            both: false,
        }
    }

    #[test]
    fn flat_items_keep_every_pixel() {
        let q = flat([200, 100, 50, 255], 8.0);
        let img = draw(std::slice::from_ref(&q), 32);
        for (x, y, p) in img.enumerate_pixels() {
            assert_eq!(p, q.texture.get_pixel(x / 2, y / 2));
        }
    }

    #[test]
    fn near_things_hide_far_ones_and_glass_mixes() {
        let img = draw(&[flat([255, 0, 0, 255], 9.0), flat([0, 255, 0, 255], 1.0)], 16);
        assert_eq!(img.get_pixel(8, 8).0, [255, 0, 0, 255]);
        let img = draw(&[flat([0, 0, 255, 128], 9.0), flat([255, 0, 0, 255], 1.0)], 16);
        let [r, _, b, a] = img.get_pixel(8, 8).0;
        assert!(a == 255 && r.abs_diff(127) < 3 && b.abs_diff(128) < 3);
        let away = Quad { normal: [0.0, 0.0, -1.0], ..flat([255; 4], 1.0) };
        assert_eq!(draw(&[away], 16).get_pixel(8, 8).0[3], 0);
    }

    #[test]
    fn the_sides_of_a_block_are_lit_like_in_the_game() {
        let m = Affine::turns([30.0, 225.0, 0.0]);
        for (n, want) in [([0.0, 1.0, 0.0], 1.0), ([1.0, 0.0, 0.0], 0.8), ([0.0, 0.0, -1.0], 0.6)] {
            let v = m.direction(n);
            assert!(v[2] > 0.0 && (light(v) - want).abs() < 0.01, "{n:?} {}", light(v));
        }
        assert!(m.direction([1.0, 0.0, 0.0])[0] < 0.0, "east is on the left");
    }

    #[test]
    fn transformations_combine_from_the_inside_out() {
        let m = Affine::shift([1.0, 0.0, 0.0]).then_inner(&Affine::turn(2, 90.0));
        let p = m.point([1.0, 0.0, 0.0]);
        assert!((p[0] - 1.0).abs() < 1e-5 && (p[1] - 1.0).abs() < 1e-5);
        let half = Affine::quaternion([1.0, 0.0, 0.0, 0.0]).point([0.0, 1.0, 2.0]);
        assert!((half[1] + 1.0).abs() < 1e-5 && (half[2] + 2.0).abs() < 1e-5);
        assert_eq!(Affine::scale([2.0; 3]).around([8.0; 3]).point([8.0; 3]), [8.0; 3]);
    }
}
