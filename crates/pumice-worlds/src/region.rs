//! Anvil region files (`r.X.Z.mca`): 32 x 32 chunks behind an 8 KiB header, with oversized
//! chunks in separate `c.X.Z.mcc` files.

use crate::nbt::Compression;
use pumice_base::prelude::*;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

const SECTOR: u64 = 4096;
const EXTERNAL: u8 = 0x80;

/// How one chunk is compressed inside a region file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ChunkCodec {
    Gzip = 1,
    Zlib = 2,
    None = 3,
    Lz4 = 4,
}

impl ChunkCodec {
    fn from_id(id: u8) -> Result<Self> {
        Ok(match id {
            1 => Self::Gzip,
            2 => Self::Zlib,
            3 => Self::None,
            4 => Self::Lz4,
            127 => return Err(Error::unsupported("This chunk uses a compression added by a mod")),
            _ => return Err(Error::corrupt(format!("Unknown chunk compression {id}"))),
        })
    }
    fn decode(self, data: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Gzip => Compression::Gzip.decompress(data),
            Self::Zlib => Compression::Zlib.decompress(data),
            Self::None => Ok(data.to_vec()),
            Self::Lz4 => lz4::decode(data),
        }
    }
    fn encode(self, raw: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Gzip => Compression::Gzip.compress(raw),
            Self::Zlib => Compression::Zlib.compress(raw),
            Self::None => Ok(raw.to_vec()),
            Self::Lz4 => Ok(lz4::encode(raw)),
        }
    }
}

/// A chunk listed in a region header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkEntry {
    /// Chunk coordinates in the world.
    pub x: i32,
    pub z: i32,
    /// Seconds since the epoch of the last save.
    pub timestamp: u32,
    sector: u32,
    sectors: u32,
}

impl ChunkEntry {
    pub fn size(&self) -> u64 {
        u64::from(self.sectors) * SECTOR
    }
    /// Points outside a file of `len` bytes, or into the header. Files may end mid-sector.
    pub(crate) fn is_out_of(&self, len: u64) -> bool {
        self.sector < 2 || self.sectors == 0 || u64::from(self.sector) * SECTOR + 5 > len
    }
}

/// An open region file. A missing or empty file is a region without chunks.
pub struct Region {
    path: PathBuf,
    pub x: i32,
    pub z: i32,
    len: u64,
    file: Option<File>,
    slots: Vec<Option<ChunkEntry>>,
}

/// `r.-1.2.mca` -> `(-1, 2)`
pub fn parse_name(name: &str) -> Option<(i32, i32)> {
    let mut it = name.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
    let pos = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    it.next().is_none().then_some(pos)
}

/// Region files of a folder, sorted by position. A missing folder has none.
pub fn list(dir: &Path) -> Vec<(i32, i32, PathBuf)> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| parse_name(e.file_name().to_str()?).map(|(x, z)| (x, z, e.path())))
        .collect();
    v.sort();
    v
}

impl Region {
    /// Region file that holds a chunk.
    pub fn path_for(dir: &Path, cx: i32, cz: i32) -> PathBuf {
        dir.join(format!("r.{}.{}.mca", cx >> 5, cz >> 5))
    }

    pub fn open(path: &Path) -> Result<Self> {
        let (x, z) = path
            .file_name()
            .and_then(|n| parse_name(n.to_str()?))
            .ok_or_else(|| Error::invalid(format!("{} is not a region file name", path.display())))?;
        let mut me = Self { path: path.to_path_buf(), x, z, len: 0, file: None, slots: vec![None; 1024] };
        let mut f = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(me),
            Err(e) => return Err(e).with_ctx(|| format!("Opening {}", path.display())),
        };
        me.len = f.metadata()?.len();
        if me.len == 0 {
            return Ok(me);
        }
        let mut head = [0u8; 8192];
        f.read_exact(&mut head).map_err(|_| Error::corrupt(format!("{} is cut short", path.display())))?;
        let word = |i: usize| u32::from_be_bytes([head[i * 4], head[i * 4 + 1], head[i * 4 + 2], head[i * 4 + 3]]);
        for (i, slot) in me.slots.iter_mut().enumerate() {
            let loc = word(i);
            if loc != 0 {
                *slot = Some(ChunkEntry {
                    x: (x << 5) + (i % 32) as i32,
                    z: (z << 5) + (i / 32) as i32,
                    timestamp: word(1024 + i),
                    sector: loc >> 8,
                    sectors: loc & 0xFF,
                });
            }
        }
        me.file = Some(f);
        Ok(me)
    }

    pub fn chunks(&self) -> impl Iterator<Item = &ChunkEntry> {
        self.slots.iter().flatten()
    }

    fn slot(&self, cx: i32, cz: i32) -> Result<usize> {
        if (cx >> 5, cz >> 5) != (self.x, self.z) {
            return Err(Error::invalid(format!("Chunk {cx}, {cz} is not in region {}, {}", self.x, self.z)));
        }
        Ok(((cz & 31) * 32 + (cx & 31)) as usize)
    }

    fn external_path(&self, e: &ChunkEntry) -> PathBuf {
        self.path.with_file_name(format!("c.{}.{}.mcc", e.x, e.z))
    }

    /// Length and compression byte, checked against the file.
    fn header(&mut self, e: ChunkEntry) -> Result<(u32, u8)> {
        let bad = |why: &str| Error::corrupt(format!("Chunk {}, {} is damaged: {why}", e.x, e.z));
        let at = u64::from(e.sector) * SECTOR;
        if e.is_out_of(self.len) {
            return Err(bad("it points outside the file"));
        }
        let f = self.file.as_mut().ok_or_else(|| bad("the file is empty"))?;
        f.seek(SeekFrom::Start(at))?;
        let mut h = [0; 5];
        f.read_exact(&mut h)?;
        let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
        if n == 0 || u64::from(n) + 4 > e.size() || at + 4 + u64::from(n) > self.len {
            return Err(bad("its length is wrong"));
        }
        Ok((n, h[4]))
    }

    /// Check that an entry points at something that looks like a chunk, without unpacking it.
    pub fn check(&mut self, e: ChunkEntry) -> Result<()> {
        let (_, id) = self.header(e)?;
        if id & EXTERNAL != 0 && !self.external_path(&e).is_file() {
            return Err(Error::corrupt(format!("Chunk {}, {} is damaged: its .mcc file is missing", e.x, e.z)));
        }
        if id & !EXTERNAL != 127 {
            ChunkCodec::from_id(id & !EXTERNAL)?;
        }
        Ok(())
    }

    /// Uncompressed NBT of a chunk, or `None` when it was never saved.
    pub fn read(&mut self, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let i = self.slot(cx, cz)?;
        let Some(e) = self.slots[i] else { return Ok(None) };
        let (n, id) = self.header(e)?;
        let codec = ChunkCodec::from_id(id & !EXTERNAL)?;
        let data = if id & EXTERNAL != 0 {
            let p = self.external_path(&e);
            std::fs::read(&p).with_ctx(|| format!("Reading {}", p.display()))?
        } else {
            let mut data = vec![0; n as usize - 1];
            self.file.as_mut().ctx("The region file is empty")?.read_exact(&mut data)?;
            data
        };
        codec.decode(&data).with_ctx(|| format!("Reading chunk {cx}, {cz}")).map(Some)
    }

    /// Replace (`Some`, uncompressed NBT) or delete (`None`) chunks. The file is rebuilt next to
    /// the old one and swapped in, which also reclaims unused space. Returns the bytes freed,
    /// negative when the file grew.
    pub fn write(mut self, changes: BTreeMap<(i32, i32), Option<Vec<u8>>>) -> Result<i64> {
        let mut edits: BTreeMap<usize, Option<Vec<u8>>> = BTreeMap::new();
        for ((x, z), data) in changes {
            edits.insert(self.slot(x, z)?, data);
        }
        let before = self.len as i64;
        let mut stale = vec![];
        let mut head = vec![0u8; 8192];
        let tmp = self.path.with_extension(format!("mca.{}.tmp", std::process::id()));
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut run = |me: &mut Self, stale: &mut Vec<PathBuf>, head: &mut Vec<u8>| -> Result<u32> {
            let mut out = BufWriter::new(File::create(&tmp)?);
            out.write_all(head)?;
            let mut sector = 2u32;
            for i in 0..1024 {
                let old = me.slots[i];
                let (time, body) = match (edits.remove(&i), old) {
                    (None, None) => continue,
                    (None, Some(e)) => match me.header(e) {
                        Ok((n, id)) => {
                            let mut b = Vec::with_capacity(n as usize + 4);
                            b.extend(n.to_be_bytes());
                            b.push(id);
                            b.resize(n as usize + 4, 0);
                            me.file.as_mut().ctx("The region file is empty")?.read_exact(&mut b[5..])?;
                            (e.timestamp, b)
                        }
                        // Unreadable entries that nobody asked to remove must not vanish silently.
                        Err(err) => {
                            return Err(err.hint("Run the world health check and remove damaged chunks first."));
                        }
                    },
                    (Some(None), old) => {
                        stale.extend(old.map(|e| me.external_path(&e)));
                        continue;
                    }
                    (Some(Some(raw)), old) => {
                        let id = old.and_then(|e| me.header(e).ok()).map_or(2, |(_, id)| id & !EXTERNAL);
                        let codec = ChunkCodec::from_id(id).unwrap_or(ChunkCodec::Zlib);
                        let data = codec.encode(&raw)?;
                        let e = ChunkEntry {
                            x: (me.x << 5) + (i % 32) as i32,
                            z: (me.z << 5) + (i / 32) as i32,
                            timestamp: 0,
                            sector: 0,
                            sectors: 0,
                        };
                        let external = me.external_path(&e);
                        let mut b = vec![];
                        if data.len() as u64 + 5 > 255 * SECTOR {
                            fsx::write_atomic(&external, &data)?;
                            b.extend(1u32.to_be_bytes());
                            b.push(codec as u8 | EXTERNAL);
                        } else {
                            stale.push(external);
                            b.extend((data.len() as u32 + 1).to_be_bytes());
                            b.push(codec as u8);
                            b.extend(data);
                        }
                        ((now_ms() / 1000) as u32, b)
                    }
                };
                let count = (body.len() as u64).div_ceil(SECTOR) as u32;
                out.write_all(&body)?;
                let pad = u64::from(count) * SECTOR - body.len() as u64;
                std::io::copy(&mut std::io::repeat(0).take(pad), &mut out)?;
                head[i * 4..i * 4 + 4].copy_from_slice(&(sector << 8 | count).to_be_bytes());
                head[4096 + i * 4..4100 + i * 4].copy_from_slice(&time.to_be_bytes());
                sector += count;
            }
            let mut f = out.into_inner().map_err(|e| Error::io(e.to_string()))?;
            f.seek(SeekFrom::Start(0))?;
            f.write_all(head)?;
            f.sync_data()?;
            Ok(sector)
        };
        let result = run(&mut self, &mut stale, &mut head);
        // Windows cannot replace a file that is still open.
        self.file = None;
        let done = result.and_then(|sectors| {
            if sectors == 2 {
                std::fs::remove_file(&tmp)?;
                fsx::remove_all(&self.path)?;
                return Ok(0);
            }
            fsx::rename_retry(&tmp, &self.path)?;
            Ok(i64::from(sectors) * SECTOR as i64)
        });
        let after = done
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
            .with_ctx(|| format!("Writing {}", self.path.display()))?;
        // Only after the header no longer mentions them.
        for p in stale {
            fsx::remove_all(&p)?;
        }
        Ok(before - after)
    }
}

/// The framing of lz4-java's `LZ4BlockOutputStream`, which the game uses.
mod lz4 {
    use pumice_base::prelude::*;

    const MAGIC: &[u8; 8] = b"LZ4Block";
    const RAW: u8 = 0x10;
    const LZ4: u8 = 0x20;
    const BLOCK: usize = 64 * 1024;
    /// lz4-java keeps only 28 bits of the checksum.
    const MASK: u32 = 0x0FFF_FFFF;

    pub fn decode(mut data: &[u8]) -> Result<Vec<u8>> {
        let bad = || Error::corrupt("The LZ4 data is damaged");
        let mut out = vec![];
        while !data.is_empty() {
            let (head, rest) = data.split_at_checked(21).ok_or_else(bad)?;
            if &head[..8] != MAGIC {
                return Err(bad());
            }
            let int = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let (packed, size, sum) = (int(9) as usize, int(13) as usize, int(17));
            if size == 0 {
                break;
            }
            // The largest block size the format can declare is 32 MiB.
            if size > 32 << 20 || (out.len() + size) as u64 > 256 << 20 {
                return Err(bad());
            }
            let (body, next) = rest.split_at_checked(packed).ok_or_else(bad)?;
            let block = match head[8] & 0xF0 {
                RAW => body.to_vec(),
                LZ4 => lz4_flex::block::decompress(body, size).map_err(|_| bad())?,
                _ => return Err(bad()),
            };
            if block.len() != size || xxh32(&block, 0x9747_b28c) & MASK != sum & MASK {
                return Err(bad());
            }
            out.extend(block);
            data = next;
        }
        Ok(out)
    }

    pub fn encode(raw: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        // Low nibble: log2(block size) - 10.
        let level = 6;
        for block in raw.chunks(BLOCK) {
            let packed = lz4_flex::block::compress(block);
            let (method, body) = if packed.len() < block.len() { (LZ4, &packed[..]) } else { (RAW, block) };
            frame(&mut out, method | level, body, block.len(), xxh32(block, 0x9747_b28c) & MASK);
        }
        frame(&mut out, RAW | level, &[], 0, 0);
        out
    }

    fn frame(out: &mut Vec<u8>, token: u8, body: &[u8], size: usize, sum: u32) {
        out.extend(MAGIC);
        out.push(token);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend((size as u32).to_le_bytes());
        out.extend(sum.to_le_bytes());
        out.extend(body);
    }

    pub fn xxh32(data: &[u8], seed: u32) -> u32 {
        const P: [u32; 5] = [0x9E37_79B1, 0x85EB_CA77, 0xC2B2_AE3D, 0x27D4_EB2F, 0x1656_67B1];
        let round = |a: u32, w: u32| a.wrapping_add(w.wrapping_mul(P[1])).rotate_left(13).wrapping_mul(P[0]);
        let (stripes, tail) = data.as_chunks::<16>();
        let mut h = if data.len() >= 16 {
            let mut v = [
                seed.wrapping_add(P[0]).wrapping_add(P[1]),
                seed.wrapping_add(P[1]),
                seed,
                seed.wrapping_sub(P[0]),
            ];
            for s in stripes {
                for (lane, w) in v.iter_mut().zip(s.as_chunks::<4>().0) {
                    *lane = round(*lane, u32::from_le_bytes(*w));
                }
            }
            v[0].rotate_left(1)
                .wrapping_add(v[1].rotate_left(7))
                .wrapping_add(v[2].rotate_left(12))
                .wrapping_add(v[3].rotate_left(18))
        } else {
            seed.wrapping_add(P[4])
        };
        h = h.wrapping_add(data.len() as u32);
        let (words, rest) = tail.as_chunks::<4>();
        for w in words {
            h = h.wrapping_add(u32::from_le_bytes(*w).wrapping_mul(P[2])).rotate_left(17).wrapping_mul(P[3]);
        }
        for b in rest {
            h = h.wrapping_add(u32::from(*b).wrapping_mul(P[4])).rotate_left(11).wrapping_mul(P[0]);
        }
        h = (h ^ h >> 15).wrapping_mul(P[1]);
        h = (h ^ h >> 13).wrapping_mul(P[2]);
        h ^ h >> 16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize) -> Vec<u8> {
        let mut s = 0x1234_5678u32;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                s as u8
            })
            .collect()
    }

    type Change = ((i32, i32), Option<Vec<u8>>);

    fn put(path: &Path, items: Vec<Change>) {
        Region::open(path).unwrap().write(items.into_iter().collect()).unwrap();
    }

    #[test]
    fn write_read_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = Region::path_for(dir.path(), -1, 40);
        assert!(path.ends_with("r.-1.1.mca"));
        let big = noise(1_300_000);
        put(&path, vec![((-1, 40), Some(b"small".to_vec())), ((-32, 63), Some(noise(9000))), ((-5, 50), Some(big.clone()))]);
        let mcc = dir.path().join("c.-5.50.mcc");
        assert!(mcc.is_file());
        assert_eq!(std::fs::metadata(&path).unwrap().len() % 4096, 0);

        let mut r = Region::open(&path).unwrap();
        assert_eq!(r.read(-1, 40).unwrap().unwrap(), b"small");
        assert_eq!(r.read(-32, 63).unwrap().unwrap(), noise(9000));
        assert_eq!(r.read(-5, 50).unwrap().unwrap(), big);
        assert!(r.read(-2, 40).unwrap().is_none());
        assert!(r.read(0, 0).is_err(), "other region");
        for e in r.chunks().copied().collect::<Vec<_>>() {
            r.check(e).unwrap();
        }

        // Editing one chunk leaves the others and their timestamps alone.
        let before: Vec<_> = r.chunks().map(|c| (c.x, c.timestamp)).collect();
        drop(r);
        put(&path, vec![((-5, 50), Some(b"now small".to_vec()))]);
        assert!(!mcc.exists());
        let mut r = Region::open(&path).unwrap();
        assert_eq!(r.chunks().count(), before.len());
        assert_eq!(r.read(-32, 63).unwrap().unwrap(), noise(9000));
        assert_eq!(r.read(-5, 50).unwrap().unwrap(), b"now small");
        drop(r);

        put(&path, vec![((-1, 40), None), ((-5, 50), None)]);
        assert_eq!(Region::open(&path).unwrap().chunks().count(), 1);
        put(&path, vec![((-32, 63), None)]);
        assert!(!path.exists(), "an empty region is removed");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn every_codec_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        for codec in [ChunkCodec::Gzip, ChunkCodec::Zlib, ChunkCodec::None, ChunkCodec::Lz4] {
            let path = dir.path().join(format!("r.{}.0.mca", codec as u8));
            let cx = codec as i32 * 32;
            let raw = [vec![7; 70_000], noise(70_000)].concat();
            let data = codec.encode(&raw).unwrap();
            let mut bytes = vec![0u8; 8192];
            let sectors = (data.len() + 5).div_ceil(4096);
            bytes[..4].copy_from_slice(&(2u32 << 8 | sectors as u32).to_be_bytes());
            bytes.extend((data.len() as u32 + 1).to_be_bytes());
            bytes.push(codec as u8);
            bytes.extend(&data);
            // The game does not always pad the last sector.
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(Region::open(&path).unwrap().read(cx, 0).unwrap().unwrap(), raw);
            put(&path, vec![((cx, 0), Some(b"edited".to_vec()))]);
            let mut r = Region::open(&path).unwrap();
            assert_eq!(r.read(cx, 0).unwrap().unwrap(), b"edited");
            let e = *r.chunks().next().unwrap();
            assert_eq!(r.header(e).unwrap().1, codec as u8);
        }
    }

    #[test]
    fn damaged_entries_are_reported_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.0.0.mca");
        put(&path, vec![((0, 0), Some(b"ok".to_vec()))]);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[4..8].copy_from_slice(&(9000u32 << 8 | 1).to_be_bytes());
        std::fs::write(&path, &bytes).unwrap();
        assert!(Region::open(&path).unwrap().read(1, 0).is_err());
        assert!(Region::open(&path).unwrap().write([((0, 0), None)].into()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "a refused write changes nothing");
        put(&path, vec![((1, 0), None)]);
        assert_eq!(Region::open(&path).unwrap().read(0, 0).unwrap().unwrap(), b"ok");
    }

    #[test]
    fn xxhash_vectors() {
        assert_eq!(lz4::xxh32(b"", 0), 0x02CC_5D05);
        assert_eq!(lz4::xxh32(b"abc", 0), 0x32D1_53FF);
        assert_eq!(lz4::xxh32(b"Nobody inspects the spammish repetition", 0), 0xE229_3B2F);
    }
}
