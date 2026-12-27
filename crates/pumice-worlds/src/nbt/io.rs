//! Reading and writing the binary form.

use super::{Compound, List, MAX_DEPTH, NbtStr, Tag, TagKind};
use pumice_base::prelude::*;
use std::io::{Read, Write};

/// Largest decompressed document accepted. Real files are a few megabytes at most.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// A tag takes about 32 bytes in memory, so this caps a hostile file at well under 1 GB.
const MAX_TAGS: usize = 16_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Compression {
    None,
    Gzip,
    Zlib,
}

impl Compression {
    pub fn detect(bytes: &[u8]) -> Self {
        match bytes {
            [0x1F, 0x8B, ..] => Self::Gzip,
            // CMF 0x78 (deflate, 32K window) and a valid header checksum.
            [0x78, flg, ..] if (0x7800 + u16::from(*flg)) % 31 == 0 => Self::Zlib,
            _ => Self::None,
        }
    }

    pub fn decompress(self, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(bytes.len().saturating_mul(4).min(64 << 20));
        let n = match self {
            Self::None => return Ok(bytes.to_vec()),
            Self::Gzip => flate2::read::MultiGzDecoder::new(bytes).take(MAX_BYTES + 1).read_to_end(&mut out),
            Self::Zlib => flate2::read::ZlibDecoder::new(bytes).take(MAX_BYTES + 1).read_to_end(&mut out),
        }
        .map_err(|e| Error::corrupt(format!("The compressed data is damaged: {e}")))?;
        if n as u64 > MAX_BYTES {
            return Err(Error::corrupt("The file is too large to open"));
        }
        Ok(out)
    }

    pub fn compress(self, bytes: &[u8]) -> Result<Vec<u8>> {
        let level = flate2::Compression::default();
        Ok(match self {
            Self::None => bytes.to_vec(),
            Self::Gzip => {
                let mut e = flate2::write::GzEncoder::new(Vec::new(), level);
                e.write_all(bytes)?;
                e.finish()?
            }
            Self::Zlib => {
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), level);
                e.write_all(bytes)?;
                e.finish()?
            }
        })
    }
}

/// A whole NBT document.
#[derive(Debug, Clone, PartialEq)]
pub struct NbtFile {
    /// Name of the root tag, nearly always empty.
    pub name: NbtStr,
    pub root: Tag,
    pub compression: Compression,
    /// Bytes after the root tag. Kept, not interpreted.
    pub trailing: Vec<u8>,
}

impl NbtFile {
    pub fn new(root: Compound, compression: Compression) -> Self {
        Self { name: NbtStr::default(), root: Tag::Compound(root), compression, trailing: vec![] }
    }

    /// Parse a file, detecting gzip, zlib or no compression.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let compression = Compression::detect(bytes);
        let mut file = match compression {
            Compression::None => Self::parse_raw(bytes)?,
            c => Self::parse_raw(&c.decompress(bytes)?)?,
        };
        file.compression = compression;
        Ok(file)
    }

    /// Parse uncompressed NBT.
    pub fn parse_raw(bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() {
            return Err(Error::corrupt("The file is empty").hint("The game or the computer probably crashed while saving it."));
        }
        let mut r = Reader { b: bytes, at: 0, tags: 0 };
        let kind = r.kind()?;
        if kind == TagKind::End {
            return Err(Error::corrupt("This is not an NBT file"));
        }
        let name = r.string()?;
        let root = r.tag(kind, 0)?;
        Ok(Self { name, root, compression: Compression::None, trailing: bytes[r.at..].to_vec() })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_ctx(|| format!("Reading {}", path.display()))?;
        Self::parse(&bytes).with_ctx(|| format!("Reading {}", path.display()))
    }

    /// Uncompressed NBT.
    pub fn to_raw(&self) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(4096);
        out.push(self.root.kind() as u8);
        write_str(&mut out, &self.name)?;
        write_payload(&mut out, &self.root)?;
        out.extend(&self.trailing);
        Ok(out)
    }

    /// The file contents, with the compression it was read with.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.compression.compress(&self.to_raw()?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        fsx::write_atomic(path, &self.to_bytes()?)
    }

    pub fn compound(&self) -> Result<&Compound> {
        self.root.as_compound().ok_or_else(|| Error::corrupt("The root of this NBT file is not a compound"))
    }

    pub fn compound_mut(&mut self) -> Result<&mut Compound> {
        self.root.as_compound_mut().ok_or_else(|| Error::corrupt("The root of this NBT file is not a compound"))
    }
}

/// Size of the types that always take the same space.
fn width(kind: TagKind) -> Option<usize> {
    match kind {
        TagKind::Byte => Some(1),
        TagKind::Short => Some(2),
        TagKind::Int | TagKind::Float => Some(4),
        TagKind::Long | TagKind::Double => Some(8),
        _ => None,
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    tags: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len());
        let Some(end) = end else {
            return Err(Error::corrupt(format!("The NBT data ends too early (at byte {})", self.b.len())));
        };
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn arr<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn kind(&mut self) -> Result<TagKind> {
        let at = self.at;
        let [id] = self.arr()?;
        TagKind::from_id(id).ok_or_else(|| Error::corrupt(format!("Unknown NBT tag type {id} at byte {at}")))
    }

    fn string(&mut self) -> Result<NbtStr> {
        let n = u16::from_be_bytes(self.arr()?);
        Ok(NbtStr::from_raw(self.take(n.into())?))
    }

    /// Length prefix of arrays and lists. The game reads negative values as zero.
    fn len(&mut self) -> Result<usize> {
        Ok(i32::from_be_bytes(self.arr()?).max(0) as usize)
    }

    fn array(&mut self, width: usize) -> Result<&'a [u8]> {
        let n = self.len()?;
        self.take(n.saturating_mul(width))
    }

    fn tag(&mut self, kind: TagKind, depth: usize) -> Result<Tag> {
        self.tags += 1;
        if self.tags > MAX_TAGS {
            return Err(Error::corrupt("The NBT data has too many entries"));
        }
        if depth > MAX_DEPTH {
            return Err(Error::corrupt("The NBT data is nested too deeply"));
        }
        match kind {
            TagKind::List => self.list(depth),
            TagKind::Compound => self.compound(depth),
            _ => self.leaf(kind),
        }
    }

    // Leaves are read in their own function: `tag` recurses, and their temporaries would make
    // every level of nesting use several kilobytes of stack.
    #[inline(never)]
    fn leaf(&mut self, kind: TagKind) -> Result<Tag> {
        Ok(match kind {
            TagKind::Byte => Tag::Byte(i8::from_be_bytes(self.arr()?)),
            TagKind::Short => Tag::Short(i16::from_be_bytes(self.arr()?)),
            TagKind::Int => Tag::Int(i32::from_be_bytes(self.arr()?)),
            TagKind::Long => Tag::Long(i64::from_be_bytes(self.arr()?)),
            TagKind::Float => Tag::Float(f32::from_be_bytes(self.arr()?)),
            TagKind::Double => Tag::Double(f64::from_be_bytes(self.arr()?)),
            TagKind::ByteArray => Tag::ByteArray(self.array(1)?.iter().map(|b| *b as i8).collect()),
            TagKind::String => Tag::String(self.string()?),
            TagKind::IntArray => {
                Tag::IntArray(self.array(4)?.as_chunks::<4>().0.iter().map(|c| i32::from_be_bytes(*c)).collect())
            }
            TagKind::LongArray => {
                Tag::LongArray(self.array(8)?.as_chunks::<8>().0.iter().map(|c| i64::from_be_bytes(*c)).collect())
            }
            TagKind::End | TagKind::List | TagKind::Compound => return Err(Error::corrupt("Unexpected end tag")),
        })
    }

    #[inline(never)]
    fn list(&mut self, depth: usize) -> Result<Tag> {
        let kind = self.kind()?;
        let n = self.len()?;
        if kind == TagKind::End && n > 0 {
            return Err(Error::corrupt("A list has items without a type"));
        }
        // Every item takes at least one byte, so a lying length cannot reserve much.
        let mut items = Vec::with_capacity(n.min(self.b.len() - self.at).min(4096));
        for _ in 0..n {
            items.push(self.tag(kind, depth + 1)?);
        }
        Ok(Tag::List(List { kind, items }))
    }

    #[inline(never)]
    fn compound(&mut self, depth: usize) -> Result<Tag> {
        let mut entries = Vec::new();
        loop {
            let kind = self.kind()?;
            if kind == TagKind::End {
                return Ok(Tag::Compound(Compound(entries)));
            }
            let name = self.string()?;
            entries.push((name, self.tag(kind, depth + 1)?));
        }
    }

    /// Step over a payload without building it. Keeps its own stack instead of recursing.
    fn skip(&mut self, kind: TagKind, depth: usize) -> Result<()> {
        // Containers being read: a list with its type and items left, or a compound.
        let mut open: Vec<Option<(TagKind, usize)>> = vec![];
        let mut next = kind;
        loop {
            match next {
                TagKind::List => {
                    let kind = self.kind()?;
                    let n = self.len()?;
                    match width(kind) {
                        Some(w) => drop(self.take(n.saturating_mul(w))?),
                        None => open.push(Some((kind, n))),
                    }
                }
                TagKind::Compound => open.push(None),
                leaf => self.skip_leaf(leaf)?,
            }
            if depth + open.len() > MAX_DEPTH + 1 {
                return Err(Error::corrupt("The NBT data is nested too deeply"));
            }
            // Find the next value, closing what is finished.
            next = loop {
                match open.last_mut() {
                    None => return Ok(()),
                    Some(Some((kind, left))) if *left > 0 => {
                        *left -= 1;
                        break *kind;
                    }
                    Some(None) => {
                        let kind = self.kind()?;
                        if kind != TagKind::End {
                            self.string_skip()?;
                            break kind;
                        }
                    }
                    Some(_) => {}
                }
                open.pop();
            };
        }
    }

    fn skip_leaf(&mut self, kind: TagKind) -> Result<()> {
        match (width(kind), kind) {
            (Some(n), _) => self.take(n)?,
            (_, TagKind::ByteArray) => self.array(1)?,
            (_, TagKind::IntArray) => self.array(4)?,
            (_, TagKind::LongArray) => self.array(8)?,
            (_, TagKind::String) => self.string_skip()?,
            _ => return Err(Error::corrupt("Unexpected end tag")),
        };
        Ok(())
    }

    fn string_skip(&mut self) -> Result<&'a [u8]> {
        let n = u16::from_be_bytes(self.arr()?);
        self.take(n.into())
    }
}

/// Find a whole number at a path of compound keys in uncompressed NBT, without building the tree.
/// Used to scan thousands of chunks.
pub fn find_long(raw: &[u8], path: &[&str]) -> Result<Option<i64>> {
    let mut r = Reader { b: raw, at: 0, tags: 0 };
    if r.kind()? != TagKind::Compound {
        return Ok(None);
    }
    r.string_skip()?;
    let mut depth = 0;
    loop {
        let kind = r.kind()?;
        if kind == TagKind::End {
            return Ok(None);
        }
        let name = r.string_skip()?;
        if path.get(depth).is_some_and(|p| p.as_bytes() == name) {
            if depth + 1 == path.len() {
                return Ok(r.tag(kind, depth)?.as_i64());
            }
            if kind != TagKind::Compound {
                return Ok(None);
            }
            depth += 1;
        } else {
            r.skip(kind, depth + 1)?;
        }
    }
}

fn write_str(out: &mut Vec<u8>, s: &NbtStr) -> Result<()> {
    let n = u16::try_from(s.raw().len())
        .map_err(|_| Error::invalid("A text is too long for NBT").hint("The limit is 65,535 bytes."))?;
    out.extend(n.to_be_bytes());
    out.extend(s.raw());
    Ok(())
}

fn write_len(out: &mut Vec<u8>, n: usize) -> Result<()> {
    let n = i32::try_from(n).map_err(|_| Error::invalid("A list is too long for NBT"))?;
    out.extend(n.to_be_bytes());
    Ok(())
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) -> Result<()> {
    match tag {
        Tag::List(l) => {
            out.push(l.kind as u8);
            write_len(out, l.items.len())?;
            l.items.iter().try_for_each(|t| write_payload(out, t))
        }
        Tag::Compound(c) => {
            for (k, v) in &c.0 {
                out.push(v.kind() as u8);
                write_str(out, k)?;
                write_payload(out, v)?;
            }
            out.push(0);
            Ok(())
        }
        leaf => write_leaf(out, leaf),
    }
}

/// Apart from the recursive function for the same reason as `Reader::leaf`.
#[inline(never)]
fn write_leaf(out: &mut Vec<u8>, tag: &Tag) -> Result<()> {
    match tag {
        Tag::Byte(v) => out.extend(v.to_be_bytes()),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::String(s) => write_str(out, s)?,
        Tag::ByteArray(a) => {
            write_len(out, a.len())?;
            out.extend(a.iter().map(|b| *b as u8));
        }
        Tag::IntArray(a) => {
            write_len(out, a.len())?;
            out.extend(a.iter().flat_map(|v| v.to_be_bytes()));
        }
        Tag::LongArray(a) => {
            write_len(out, a.len())?;
            out.extend(a.iter().flat_map(|v| v.to_be_bytes()));
        }
        Tag::List(_) | Tag::Compound(_) => return write_payload(out, tag),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::snbt;

    fn sample() -> NbtFile {
        let Tag::Compound(c) = snbt::parse(
            r#"{b:1b,s:-300s,i:70000,l:-9000000000L,f:1.5f,d:-0.0d,"köy \"x\"":"a\0😀",ba:[B;1b,-2b],ia:[I;1,2],la:[L;3L],
               nested:[[1,2],[],[{a:1b}]],empty:[],c:{InhabitedTime:77L}}"#,
        )
        .unwrap() else {
            panic!()
        };
        NbtFile::new(c, Compression::None)
    }

    #[test]
    fn round_trip_is_byte_exact() {
        let mut f = sample();
        f.compound_mut().unwrap().set("typedEmpty", List::new(TagKind::Compound));
        f.compound_mut().unwrap().0.push((NbtStr::from_raw(b"\xED\xA0\xBD"), Tag::Float(f32::from_bits(0x7fc0_0001))));
        // Duplicate key, as some mods write.
        f.compound_mut().unwrap().0.push(("b".into(), Tag::Byte(2)));
        f.trailing = vec![9, 9];
        let raw = f.to_raw().unwrap();
        for c in [Compression::None, Compression::Gzip, Compression::Zlib] {
            let bytes = c.compress(&raw).unwrap();
            let back = NbtFile::parse(&bytes).unwrap();
            assert_eq!(back.compression, c);
            assert_eq!(back.to_raw().unwrap(), raw);
            assert_eq!(c.decompress(&back.to_bytes().unwrap()).unwrap(), raw);
        }
    }

    #[test]
    fn hostile_input_is_refused() {
        let raw = sample().to_raw().unwrap();
        for cut in 0..raw.len() {
            assert!(NbtFile::parse_raw(&raw[..cut]).is_err(), "cut at {cut}");
        }
        // A list that claims two billion items.
        assert!(NbtFile::parse_raw(&[9, 0, 0, 10, 0x7F, 0xFF, 0xFF, 0xFF]).is_err());
        assert!(NbtFile::parse_raw(&[9, 0, 0, 0, 0, 0, 0, 1]).is_err());
        assert!(NbtFile::parse_raw(b"{\"json\": true}").is_err());
        let mut deep = vec![9, 0, 0];
        for _ in 0..100_000 {
            deep.extend([9, 0, 0, 0, 1]);
        }
        assert!(NbtFile::parse_raw(&deep).unwrap_err().message.contains("deep"));
        // The deepest document allowed must survive every recursive function on a small stack.
        let mut edge = vec![9, 0, 0];
        for _ in 0..MAX_DEPTH - 1 {
            edge.extend([9, 0, 0, 0, 1]);
        }
        edge.extend([1, 0, 0, 0, 1, 5]);
        let f = NbtFile::parse_raw(&edge).unwrap();
        assert_eq!(f.to_raw().unwrap(), edge);
        assert!(snbt::print_pretty(&f.root).contains("5b"));
        assert!(crate::nbt::diff::diff(&f.root, &NbtFile::parse_raw(&edge).unwrap().root, 10).0.is_empty());
        assert_eq!(find_long(&[&[10, 0, 0, 9, 0, 1, b'a'][..], &edge[3..], &[4, 0, 1, b'b', 0, 0, 0, 0, 0, 0, 0, 3, 0]].concat(), &["b"]).unwrap(), Some(3));
        let long = "x".repeat(70_000);
        assert!(NbtFile::new(Compound(vec![("a".into(), Tag::from(&*long))]), Compression::None).to_raw().is_err());
    }

    #[test]
    fn finds_numbers_without_parsing() {
        let raw = sample().to_raw().unwrap();
        assert_eq!(find_long(&raw, &["c", "InhabitedTime"]).unwrap(), Some(77));
        assert_eq!(find_long(&raw, &["i"]).unwrap(), Some(70000));
        assert_eq!(find_long(&raw, &["c", "nope"]).unwrap(), None);
        assert_eq!(find_long(&raw, &["f", "x"]).unwrap(), None);
    }
}
