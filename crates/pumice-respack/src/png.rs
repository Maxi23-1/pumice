//! The few PNG operations needed here: read the size, shrink without changing a pixel, and cut
//! one frame out of an animation for the preview.

use crate::lenient;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
/// Pixels above this are not decoded: 16384 x 4096 covers every real texture and animation.
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// Width and height from the first 24 bytes.
pub fn size(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 24 || !head.starts_with(SIGNATURE) || &head[12..16] != b"IHDR" {
        return None;
    }
    let n = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    Some((n(16), n(20)))
}

struct Header {
    width: usize,
    height: usize,
    depth: u8,
    color: u8,
    interlaced: bool,
}

impl Header {
    fn parse(data: &[u8]) -> Option<Self> {
        let d: &[u8; 13] = data.try_into().ok()?;
        let n = |i: usize| u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        let (w, h) = (n(0), n(4));
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS || d[10] != 0 || d[11] != 0 {
            return None;
        }
        Some(Self { width: w as usize, height: h as usize, depth: d[8], color: d[9], interlaced: d[12] != 0 })
    }

    fn channels(&self) -> Option<usize> {
        Some(match self.color {
            0 | 3 => 1,
            2 => 3,
            4 => 2,
            6 => 4,
            _ => return None,
        })
    }

    fn row_bytes(&self) -> Option<usize> {
        Some((self.width * self.channels()? * usize::from(self.depth)).div_ceil(8))
    }

    /// Distance between a byte and the one it is predicted from.
    fn step(&self) -> Option<usize> {
        Some((self.channels()? * usize::from(self.depth)).div_ceil(8))
    }
}

/// Re-encode without loss. `None` when the result is not smaller or the file is unusual.
///
/// `keep_color_info` preserves colour profiles, which versions before 1.13 may apply.
pub fn optimize(png: &[u8], keep_color_info: bool) -> Option<Vec<u8>> {
    let mut at = SIGNATURE.len();
    if !png.starts_with(SIGNATURE) {
        return None;
    }
    let mut header = None;
    let (mut palette, mut transparency, mut color_info, mut idat) = (None, None, Vec::new(), Vec::new());
    loop {
        let len = u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize;
        let kind: [u8; 4] = png.get(at + 4..at + 8)?.try_into().ok()?;
        let data = png.get(at + 8..at.checked_add(8)?.checked_add(len)?)?;
        at += 12 + len;
        match &kind {
            b"IHDR" => header = Some((Header::parse(data)?, data)),
            b"PLTE" => palette = Some(data),
            b"tRNS" => transparency = Some(data),
            b"IDAT" => idat.extend_from_slice(data),
            b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" if keep_color_info => color_info.push((kind, data)),
            b"IEND" => break,
            b"acTL" => return None,
            // An unknown chunk that is needed to read the image.
            k if k[0].is_ascii_uppercase() => return None,
            _ => {}
        }
    }
    let (h, ihdr) = header?;
    let (row, step) = (h.row_bytes()?, h.step()?);
    let expected = (row + 1) * h.height;
    let limit = if h.interlaced { expected * 2 + 1024 } else { expected };
    let mut filtered = Vec::with_capacity(expected);
    ZlibDecoder::new(idat.as_slice()).take(limit as u64 + 1).read_to_end(&mut filtered).ok()?;

    let mut best: Option<Vec<u8>> = None;
    let mut consider = |ihdr: &[u8], palette: Option<&[u8]>, transparency: Option<&[u8]>, data: &[u8], level: u32| {
        let mut out = SIGNATURE.to_vec();
        chunk(&mut out, b"IHDR", ihdr);
        color_info.iter().for_each(|(kind, data)| chunk(&mut out, kind, data));
        palette.into_iter().for_each(|p| chunk(&mut out, b"PLTE", p));
        transparency.into_iter().for_each(|t| chunk(&mut out, b"tRNS", t));
        let mut z = ZlibEncoder::new(Vec::new(), Compression::new(level));
        let Ok(packed) = z.write_all(data).and_then(|()| z.finish()) else { return };
        chunk(&mut out, b"IDAT", &packed);
        chunk(&mut out, b"IEND", &[]);
        if out.len() < png.len() && best.as_ref().is_none_or(|b| out.len() < b.len()) {
            best = Some(out);
        }
    };

    if h.interlaced {
        // The seven passes are left as they are, only the compression changes.
        consider(ihdr, palette, transparency, &filtered, 9);
        return best;
    }
    if filtered.len() != expected {
        return None;
    }
    let raw = unfilter(&filtered, row, step)?;
    // Big images get two attempts instead of five: each one costs tens of milliseconds.
    let small = expected <= 1024 * 1024;
    let level = if small { 9 } else { 7 };
    consider(ihdr, palette, transparency, &filter(&raw, row, step, Strategy::Adaptive), level);
    consider(ihdr, palette, transparency, &filter(&raw, row, step, Strategy::Fixed(0)), level);
    if small {
        consider(ihdr, palette, transparency, &filtered, level);
        consider(ihdr, palette, transparency, &filter(&raw, row, step, Strategy::Fixed(2)), level);
    }
    if h.depth == 8
        && matches!(h.color, 2 | 6)
        && transparency.is_none()
        && let Some(p) = Indexed::from(&raw, &h)
    {
        let mut ihdr = ihdr.to_vec();
        (ihdr[8], ihdr[9]) = (p.depth, 3);
        let alpha = (!p.alpha.is_empty()).then_some(p.alpha.as_slice());
        consider(&ihdr, Some(&p.colors), alpha, &filter(&p.rows, p.row, 1, Strategy::Fixed(0)), level);
    }
    best
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = crate::pack::crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// Pixels as palette indices, for images with at most 256 different colours.
struct Indexed {
    depth: u8,
    row: usize,
    rows: Vec<u8>,
    colors: Vec<u8>,
    alpha: Vec<u8>,
}

impl Indexed {
    fn from(raw: &[u8], h: &Header) -> Option<Self> {
        let n = h.channels()?;
        let mut seen: HashMap<[u8; 4], u8> = HashMap::new();
        for p in raw.chunks_exact(n) {
            seen.entry(rgba(p)).or_default();
            if seen.len() > 256 {
                return None;
            }
        }
        // Transparent colours first keeps the alpha table short. Sorting makes the result repeatable.
        let mut table: Vec<[u8; 4]> = seen.keys().copied().collect();
        table.sort_unstable_by_key(|c| (c[3], *c));
        table.iter().enumerate().for_each(|(i, c)| {
            seen.insert(*c, i as u8);
        });
        let depth: u8 = match table.len() {
            0..=2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            _ => 8,
        };
        let row = (h.width * usize::from(depth)).div_ceil(8);
        let mut rows = vec![0; row * h.height];
        for (y, line) in raw.chunks_exact(h.width * n).enumerate() {
            for (x, p) in line.chunks_exact(n).enumerate() {
                let bit = x * usize::from(depth);
                rows[y * row + bit / 8] |= seen[&rgba(p)] << (8 - usize::from(depth) - bit % 8);
            }
        }
        let alpha = table.iter().map(|c| c[3]).take_while(|a| *a != 255).collect();
        Some(Self { depth, row, rows, colors: table.iter().flat_map(|c| [c[0], c[1], c[2]]).collect(), alpha })
    }
}

fn rgba(p: &[u8]) -> [u8; 4] {
    [p[0], p[1], p[2], p.get(3).copied().unwrap_or(255)]
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn predict(kind: u8, left: u8, up: u8, corner: u8) -> u8 {
    match kind {
        1 => left,
        2 => up,
        3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
        4 => paeth(left, up, corner),
        _ => 0,
    }
}

fn unfilter(data: &[u8], row: usize, step: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    for (y, line) in data.chunks_exact(row + 1).enumerate() {
        let (kind, line) = (line[0], &line[1..]);
        if kind > 4 {
            return None;
        }
        let start = y * row;
        for (x, &b) in line.iter().enumerate() {
            let i = start + x;
            let left = if x >= step { out[i - step] } else { 0 };
            let up = if y > 0 { out[i - row] } else { 0 };
            let corner = if y > 0 && x >= step { out[i - row - step] } else { 0 };
            out.push(b.wrapping_add(predict(kind, left, up, corner)));
        }
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum Strategy {
    Fixed(u8),
    /// The filter with the smallest sum of absolute differences, chosen per row.
    Adaptive,
}

fn filter(raw: &[u8], row: usize, step: usize, strategy: Strategy) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + raw.len() / row.max(1));
    let empty = vec![0; row];
    let mut candidate = vec![0; row];
    let mut chosen = vec![0; row];
    let mut previous: &[u8] = &empty;
    for line in raw.chunks_exact(row) {
        let apply = |kind: u8, to: &mut [u8]| -> u64 {
            let mut cost = 0;
            for x in 0..row {
                let (left, corner) = if x >= step { (line[x - step], previous[x - step]) } else { (0, 0) };
                let v = line[x].wrapping_sub(predict(kind, left, previous[x], corner));
                cost += u64::from((v as i8).unsigned_abs());
                to[x] = v;
            }
            cost
        };
        let kind = match strategy {
            Strategy::Fixed(kind) => {
                apply(kind, &mut chosen);
                kind
            }
            Strategy::Adaptive => {
                let mut best = (apply(0, &mut chosen), 0);
                for kind in 1..=4 {
                    let cost = apply(kind, &mut candidate);
                    if cost < best.0 {
                        best = (cost, kind);
                        std::mem::swap(&mut candidate, &mut chosen);
                    }
                }
                best.1
            }
        };
        out.push(kind);
        out.extend_from_slice(&chosen);
        previous = line;
    }
    out
}

/// Size of one animation frame, following the rules of the game. `None` for still images.
pub fn frame_size(mcmeta: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32)> {
    let v = lenient::parse(mcmeta).ok()?;
    let a = v.get("animation")?.as_object()?;
    let n = |k: &str| a.get(k).and_then(crate::formats::int).filter(|n| *n > 0);
    let (w, h) = match (n("width"), n("height")) {
        (Some(w), h) => (w, h.unwrap_or(height)),
        (None, Some(h)) => (width, h),
        (None, None) => (width.min(height), width.min(height)),
    };
    let first = a.get("frames").and_then(|f| f.get(0)).and_then(|f| crate::formats::int(f.get("index").unwrap_or(f)));
    (w <= width && h <= height).then_some((w, h, first.unwrap_or(0)))
}

/// Decode, optionally cut the `n`th frame shown and shrink to `max` pixels, and encode again.
pub fn preview(png: &[u8], mcmeta: Option<&[u8]>, frame: Option<u32>, max: Option<u32>) -> Result<Vec<u8>> {
    let (w, h) = size(png).ok_or_else(|| Error::corrupt("This is not a PNG image"))?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(Error::unsupported("The image is too large to preview"));
    }
    let mut reader = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let mut img: DynamicImage =
        reader.decode().map_err(|e| Error::corrupt(format!("The image cannot be read: {e}")))?;
    if let Some(frame) = frame {
        let (fw, fh, first) = mcmeta.and_then(|m| frame_size(m, w, h)).unwrap_or_else(|| strip(w, h));
        let columns = (w / fw).max(1);
        let index = if frame == 0 { first } else { frame }.min(columns * (h / fh).max(1) - 1);
        img = img.crop_imm(index % columns * fw, index / columns * fh, fw, fh);
    }
    if let Some(max) = max.filter(|m| *m > 0 && (img.width() > *m || img.height() > *m)) {
        img = img.resize(max, max, image::imageops::FilterType::Triangle);
    }
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::internal(format!("Encoding the preview: {e}")))?;
    Ok(out.into_inner())
}

/// A tall strip without a `.mcmeta` is still an animation in packs that lost the file.
fn strip(w: u32, h: u32) -> (u32, u32, u32) {
    if h > w && h.is_multiple_of(w) { (w, w, 0) } else { (w, h, 0) }
}

#[cfg(test)]
pub(crate) mod fixture {
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    pub fn png(w: u32, h: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, y| Rgba(color(x, y)));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    pub fn solid(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        png(w, h, |_, _| color)
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::png;
    use super::*;

    fn pixels(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory(png).unwrap().to_rgba8()
    }

    fn noise(x: u32, y: u32) -> u8 {
        (x.wrapping_mul(2_654_435_761).rotate_left(y % 31) ^ y.wrapping_mul(40_503)) as u8
    }

    #[test]
    fn optimizing_never_changes_a_pixel() {
        type Color = fn(u32, u32) -> [u8; 4];
        let cases: [(&str, u32, u32, Color); 6] = [
            ("two colours", 16, 16, |x, y| if (x + y) % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }),
            ("hidden colours under full transparency", 16, 16, |x, y| [x as u8, y as u8, 7, 0]),
            ("twelve colours, odd width", 17, 5, |x, _| {
                [(x % 12) as u8 * 20, 0, 0, if x % 12 == 3 { 80 } else { 255 }]
            }),
            ("smooth", 64, 64, |x, y| [x as u8 * 4, y as u8 * 4, (x + y) as u8, 255]),
            ("noise", 33, 40, |x, y| [noise(x, y), noise(y, x), noise(x + y, y), noise(x, x)]),
            ("one pixel", 1, 1, |_, _| [1, 2, 3, 4]),
        ];
        for (name, w, h, color) in cases {
            // Start from an uncompressed file with extra chunks, so there is always something to gain.
            let source = png(w, h, color);
            let mut fat = source[..33].to_vec();
            chunk(&mut fat, b"tEXt", &[b'x'; 500]);
            fat.extend_from_slice(&source[33..]);
            let small = optimize(&fat, false).unwrap_or_else(|| panic!("{name} should shrink"));
            assert!(small.len() < fat.len());
            assert_eq!(pixels(&small), pixels(&source), "{name}");
            assert_eq!(optimize(&fat, false).unwrap(), small, "{name} must be repeatable");
        }
    }

    #[test]
    fn every_filter_is_reversible() {
        let raw: Vec<u8> = (0..40 * 12u32).map(|i| noise(i, i / 40)).collect();
        for s in [
            Strategy::Fixed(0),
            Strategy::Fixed(1),
            Strategy::Fixed(2),
            Strategy::Fixed(3),
            Strategy::Fixed(4),
            Strategy::Adaptive,
        ] {
            assert_eq!(unfilter(&filter(&raw, 40, 4, s), 40, 4).unwrap(), raw);
        }
    }

    #[test]
    fn broken_images_are_left_alone() {
        let good = png(16, 16, |x, y| [x as u8, y as u8, 0, 255]);
        for cut in [0, 5, 20, 40, good.len() - 20] {
            assert!(optimize(&good[..cut], false).is_none());
        }
        let mut huge = good.clone();
        huge[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(optimize(&huge, false).is_none());
        assert!(preview(&huge, None, None, None).is_err());
        assert!(preview(b"nope", None, None, None).is_err());
        assert_eq!(size(&good), Some((16, 16)));
    }

    #[test]
    fn frames() {
        let strip = png(4, 12, |_, y| [(y / 4) as u8 * 100, 0, 0, 255]);
        let first = |meta: Option<&str>, frame| {
            let p = pixels(&preview(&strip, meta.map(str::as_bytes), Some(frame), None).unwrap());
            (p.dimensions(), p.get_pixel(0, 0)[0])
        };
        assert_eq!(first(Some(r#"{"animation":{}}"#), 0), ((4, 4), 0));
        assert_eq!(first(Some(r#"{"animation":{"frames":[2,0,1]}}"#), 0), ((4, 4), 200));
        assert_eq!(first(Some(r#"{"animation":{"frames":[{"index":1,"time":5}]}}"#), 0), ((4, 4), 100));
        assert_eq!(first(Some(r#"{"animation":{"height":6}}"#), 1), ((4, 6), 100));
        assert_eq!(first(None, 1), ((4, 4), 100));
        assert_eq!(first(Some(r#"{"animation":{}}"#), 99), ((4, 4), 200));
        assert!(frame_size(br#"{"texture":{"blur":true}}"#, 4, 12).is_none());
        let small = preview(&png(64, 32, |_, _| [9; 4]), None, None, Some(16)).unwrap();
        assert_eq!(size(&small), Some((16, 8)));
    }
}
