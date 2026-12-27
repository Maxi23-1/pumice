//! Reading a resource pack from a zip or a folder.
//!
//! Opening reads the list of files and `pack.mcmeta`, nothing else. Contents are read on demand
//! with positional reads, so any number of threads can share one open pack.

use crate::formats::Format;
use crate::mcmeta::PackMeta;
use crate::{par, paths};
use flate2::Crc;
use flate2::read::DeflateDecoder;
use pumice_base::prelude::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use zip::CompressionMethod;

/// Biggest single file accepted from a pack.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// More files than any real pack has.
const MAX_ENTRIES: usize = 400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "PackFileKind")]
pub enum PackKind {
    Zip,
    Folder,
}

/// The generation of pack found in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "PackLayout")]
pub enum Layout {
    /// `pack.mcmeta` and `assets/`, since 1.6.1.
    Resource,
    /// A texture pack from before 1.6.1, which needs a conversion tool.
    LegacyTexture,
    /// Minecraft: Bedrock Edition.
    Bedrock,
}

/// One file of a pack.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Path from the root of the pack.
    pub path: Box<str>,
    /// Uncompressed size.
    pub size: u64,
    /// Size inside the archive. Equal to `size` for folders.
    pub packed: u64,
    /// Checksum from the archive. `None` for folders and for archives that hide it.
    pub crc: Option<u32>,
    offset: u64,
    method: CompressionMethod,
    encrypted: bool,
}

#[derive(Debug)]
enum Reader {
    Zip(File),
    Folder(PathBuf),
}

#[derive(Debug)]
pub struct Pack {
    pub path: PathBuf,
    pub layout: Layout,
    pub meta: PackMeta,
    /// False when `pack.mcmeta` is missing or unreadable.
    pub has_meta: bool,
    /// Folder inside the archive that holds the pack, with a trailing slash, or empty.
    pub nested_in: String,
    /// Things worth telling the user, in plain English.
    pub problems: Vec<String>,
    /// Entries whose names were refused.
    pub refused: usize,
    /// Size of the archive, or of all files of a folder.
    pub size: u64,
    /// Sorted by path.
    entries: Vec<Entry>,
    reader: Reader,
}

impl Pack {
    pub fn open(path: &Path) -> Result<Self> {
        let meta = std::fs::metadata(path).with_ctx(|| format!("Opening {}", path.display()))?;
        let (raw, reader, size) = if meta.is_dir() {
            let root = folder_root(path)?;
            let raw = list_folder(&root)?;
            let size = raw.entries.iter().map(|e| e.size).sum();
            (raw, Reader::Folder(root), size)
        } else {
            let (raw, file) = list_zip(path)?;
            (raw, Reader::Zip(file), meta.len())
        };
        Self::assemble(path, raw, reader, size)
    }

    fn assemble(path: &Path, raw: Listing, reader: Reader, size: u64) -> Result<Self> {
        let Listing { mut entries, refused } = raw;
        let mut problems = Vec::new();
        let (nested_in, layout) = find_root(&entries, &mut problems);
        if !nested_in.is_empty() {
            entries.retain_mut(|e| match e.path.strip_prefix(nested_in.as_str()) {
                Some(rest) if !rest.is_empty() => {
                    e.path = rest.into();
                    true
                }
                _ => false,
            });
        }
        entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        entries.dedup_by(|b, a| a.path == b.path);
        let mut pack = Pack {
            path: path.to_path_buf(),
            layout,
            meta: PackMeta::default(),
            has_meta: false,
            nested_in,
            problems,
            refused,
            size,
            entries,
            reader,
        };
        match pack.find("pack.mcmeta") {
            Some(i) => match pack.read(i).and_then(|b| PackMeta::parse(&b)) {
                Ok(m) => {
                    pack.problems.extend(m.problems.iter().cloned());
                    pack.meta = m;
                    pack.has_meta = true;
                }
                Err(e) => pack.problems.push(e.message),
            },
            None if pack.layout == Layout::Resource => {
                pack.problems.push("There is no pack.mcmeta, so the game will not list this pack".into())
            }
            None => {}
        }
        Ok(pack)
    }

    pub fn kind(&self) -> PackKind {
        match self.reader {
            Reader::Zip(_) => PackKind::Zip,
            Reader::Folder(_) => PackKind::Folder,
        }
    }

    /// File name without `.zip`.
    pub fn name(&self) -> String {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        name.strip_suffix(".zip").or_else(|| name.strip_suffix(".ZIP")).unwrap_or(&name).to_string()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, index: usize) -> &Entry {
        &self.entries[index]
    }

    /// Index of a file by its exact path from the root of the pack.
    pub fn find(&self, path: &str) -> Option<usize> {
        self.entries.binary_search_by(|e| (*e.path).cmp(path)).ok()
    }

    /// Overlay directories that apply to `target`, lowest priority first.
    pub fn overlays_for(&self, target: Format) -> Vec<&str> {
        self.meta.overlays.iter().filter(|o| o.applies(target)).map(|o| o.dir.as_str()).collect()
    }

    /// Index of the file the game sees at `path`. `target` selects the overlays; `None` ignores them.
    pub fn resolve(&self, path: &str, target: Option<Format>) -> Option<usize> {
        let overlays = target.map(|t| self.overlays_for(t)).unwrap_or_default();
        overlays.iter().rev().find_map(|dir| self.find(&format!("{dir}/{path}"))).or_else(|| self.find(path))
    }

    /// Every file under `assets/` as the game sees it: logical path and index, sorted by path.
    pub fn view(&self, target: Option<Format>) -> Vec<(&str, usize)> {
        let mut out = self.under("");
        for dir in target.map(|t| self.overlays_for(t)).unwrap_or_default() {
            let over = self.under(&format!("{dir}/"));
            if over.is_empty() {
                continue;
            }
            out.extend(over);
            // A stable sort keeps the overlay after the file it replaces.
            out.sort_by(|a, b| a.0.cmp(b.0));
            out.dedup_by(|later, kept| {
                let same = later.0 == kept.0;
                if same {
                    kept.1 = later.1;
                }
                same
            });
        }
        out
    }

    fn under(&self, prefix: &str) -> Vec<(&str, usize)> {
        let full = format!("{prefix}assets/");
        let start = self.entries.partition_point(|e| *e.path < *full);
        self.entries[start..]
            .iter()
            .enumerate()
            .take_while(|(_, e)| e.path.starts_with(&full))
            .map(|(i, e)| (&e.path[prefix.len()..], start + i))
            .collect()
    }

    /// Read a file into memory, whatever the archive claims about it.
    pub fn read(&self, index: usize) -> Result<Vec<u8>> {
        self.read_up_to(index, MAX_FILE, true)
    }

    /// The first `n` bytes of a file, without reading the rest.
    pub fn head(&self, index: usize, n: u64) -> Result<Vec<u8>> {
        self.read_up_to(index, n, false)
    }

    fn read_up_to(&self, index: usize, limit: u64, whole: bool) -> Result<Vec<u8>> {
        let e = &self.entries[index];
        let what = || format!("Reading {} in {}", e.path, self.name());
        let mut out = Vec::new();
        match &self.reader {
            Reader::Folder(root) => {
                let path = fsx::safe_join(root, &e.path)?;
                let f = File::open(path).with_ctx(what)?;
                f.take(limit + u64::from(whole)).read_to_end(&mut out).with_ctx(what)?;
            }
            Reader::Zip(file) => {
                if e.encrypted {
                    return Err(Error::unsupported("The file is encrypted").context(what()));
                }
                // The compressed size is already known to fit in the archive. When only the start is
                // wanted, the compressed start is enough: deflate never grows data by this much.
                let wanted = if whole { e.packed } else { e.packed.min(limit + limit / 8 + 1024) };
                let raw = raw_data(file, e.offset, wanted).with_ctx(what)?;
                let cap = limit + u64::from(whole);
                match e.method {
                    CompressionMethod::Stored => {
                        out = raw;
                        out.truncate(usize::try_from(cap).unwrap_or(usize::MAX));
                    }
                    CompressionMethod::Deflated => {
                        out.reserve(e.size.min(limit).min(raw.len() as u64 * 1032) as usize);
                        let r = DeflateDecoder::new(raw.as_slice()).take(cap).read_to_end(&mut out);
                        if whole {
                            r.with_ctx(what)?;
                        }
                    }
                    other => {
                        return Err(
                            Error::unsupported(format!("The game cannot read {other} compression")).context(what())
                        );
                    }
                }
            }
        }
        if whole && out.len() as u64 > limit {
            return Err(Error::corrupt("The file is too large").context(what()));
        }
        Ok(out)
    }

    /// Checksum of the content, computed when the archive does not give a usable one.
    pub fn checksum(&self, index: usize) -> Result<u32> {
        match self.entries[index].crc {
            Some(c) => Ok(c),
            None => Ok(crc32(&self.read(index)?)),
        }
    }

    /// Text files at the root that credit the author or state the licence.
    pub fn credits(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate().filter(|(_, e)| {
            let lower = e.path.to_ascii_lowercase();
            let (stem, ext) = lower.rsplit_once('.').unwrap_or((&lower, ""));
            !lower.contains('/')
                && matches!(ext, "txt" | "md" | "")
                && ["licen", "credit", "readme", "read me", "author", "copying", "terms", "about"]
                    .iter()
                    .any(|w| stem.contains(w))
        })
    }

    /// Typical texture size, such as 16 or 32. Reads a few image headers.
    pub fn resolution(&self) -> Option<u32> {
        let pick = |dirs: &[&str]| -> Vec<usize> {
            let all: Vec<usize> = (0..self.entries.len())
                .filter(|&i| {
                    let p = &self.entries[i].path;
                    p.ends_with(".png")
                        && !p.ends_with("_n.png")
                        && !p.ends_with("_s.png")
                        && dirs.iter().any(|d| p.contains(d))
                })
                .collect();
            all.iter().step_by((all.len() / 48).max(1)).copied().collect()
        };
        let mut sample = pick(&["/textures/block/", "/textures/blocks/"]);
        if sample.len() < 4 {
            sample.extend(pick(&["/textures/item/", "/textures/items/"]));
        }
        let sizes = par::map(&sample, par::readers(), 8, |&i| {
            let (w, h) = crate::png::size(&self.head(i, 33).ok()?)?;
            Some(w.min(h))
        });
        let mut counts = std::collections::BTreeMap::new();
        sizes.into_iter().flatten().for_each(|s| *counts.entry(s).or_insert(0) += 1);
        // On a tie the bigger size is the better description of the pack.
        counts.into_iter().max_by_key(|(size, n)| (*n, *size)).map(|(size, _)| size)
    }
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = Crc::new();
    c.update(bytes);
    c.sum()
}

struct Listing {
    entries: Vec<Entry>,
    refused: usize,
}

fn list_zip(path: &Path) -> Result<(Listing, File)> {
    let name = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let file = File::open(path).with_ctx(|| format!("Opening {}", path.display()))?;
    let len = file.metadata()?.len();
    let archive = zip::ZipArchive::new(At::new(&file, len)).map_err(|e| {
        Error::corrupt(format!("{} is not a valid zip file ({e})", name())).hint("Download the pack again.")
    })?;
    if archive.len() > MAX_ENTRIES {
        return Err(Error::corrupt(format!("{} lists too many files", name())));
    }
    let mut out = Listing { entries: Vec::with_capacity(archive.len()), refused: 0 };
    for i in 0..archive.len() {
        let e = archive.by_index_data(i)?;
        // Some protected packs disguise files as folders. The game opens them anyway.
        if e.is_dir() && e.size() == 0 {
            continue;
        }
        let clean = e.name().ok().and_then(|n| paths::clean(n.trim_end_matches('/')));
        let (Some(path), false) = (clean, e.is_symlink()) else {
            out.refused += 1;
            continue;
        };
        let (offset, packed) = (e.header_start(), e.compressed_size());
        if offset.checked_add(packed).is_none_or(|end| end > len) {
            out.refused += 1;
            continue;
        }
        out.entries.push(Entry {
            path: path.into(),
            size: e.size(),
            packed,
            // Packs with "protection" write zero here. The game never checks it.
            crc: Some(e.crc32()).filter(|c| *c != 0 || e.size() == 0),
            offset,
            method: e.compression(),
            encrypted: e.encrypted(),
        });
    }
    Ok((out, file))
}

/// Data of an entry that starts at `offset`, skipping its local header.
fn raw_data(file: &File, offset: u64, len: u64) -> Result<Vec<u8>> {
    const HEADER: usize = 30;
    // Room for the usual name and extra fields, so that most files need a single read.
    const GUESS: u64 = 160;
    let mut buf = vec![0; HEADER + (GUESS + len) as usize];
    let got = read_full(file, &mut buf, offset)?;
    buf.truncate(got);
    if buf.len() < HEADER || !buf.starts_with(b"PK\x03\x04") {
        return Err(Error::corrupt("The archive is damaged"));
    }
    let field = |i: usize| usize::from(u16::from_le_bytes([buf[i], buf[i + 1]]));
    let start = HEADER + field(26) + field(28);
    let end = start + len as usize;
    if buf.len() < end {
        buf.resize(len as usize, 0);
        let got = read_full(file, &mut buf, offset + start as u64)?;
        if got < buf.len() {
            return Err(Error::corrupt("The archive is cut short"));
        }
        return Ok(buf);
    }
    buf.truncate(end);
    buf.drain(..start);
    Ok(buf)
}

fn read_full(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        match read_at(file, &mut buf[done..], offset + done as u64) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

/// Buffered sequential view of a file for the central directory parser.
struct At<'a> {
    file: &'a File,
    len: u64,
    pos: u64,
    buf: Vec<u8>,
    buf_at: u64,
}

impl<'a> At<'a> {
    fn new(file: &'a File, len: u64) -> Self {
        Self { file, len, pos: 0, buf: Vec::new(), buf_at: 0 }
    }
}

impl Read for At<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let inside = self.pos.checked_sub(self.buf_at).filter(|o| *o < self.buf.len() as u64);
        let from = match inside {
            Some(o) => o as usize,
            None => {
                self.buf.resize(256 * 1024, 0);
                let n = read_at(self.file, &mut self.buf, self.pos)?;
                self.buf.truncate(n);
                self.buf_at = self.pos;
                0
            }
        };
        let n = out.len().min(self.buf.len() - from);
        out[..n].copy_from_slice(&self.buf[from..from + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for At<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

/// The folder that really holds the pack. Checked before walking, so that choosing a whole drive
/// by mistake fails at once.
fn folder_root(path: &Path) -> Result<PathBuf> {
    let looks_right = |p: &Path| {
        ["pack.mcmeta", "assets", "pack.txt", "terrain.png", "manifest.json"].iter().any(|n| p.join(n).exists())
    };
    if looks_right(path) {
        return Ok(path.to_path_buf());
    }
    let mut inner: Vec<PathBuf> =
        std::fs::read_dir(path)?.flatten().map(|e| e.path()).filter(|p| p.is_dir() && looks_right(p)).collect();
    inner.sort();
    inner.into_iter().next().ok_or_else(|| {
        Error::invalid(format!("{} is not a resource pack", path.display()))
            .hint("Choose the folder that contains pack.mcmeta.")
    })
}

fn list_folder(root: &Path) -> Result<Listing> {
    let mut out = Listing { entries: Vec::new(), refused: 0 };
    let hidden = |e: &walkdir::DirEntry| e.depth() > 0 && matches!(e.file_name().to_str(), Some(".git" | "__MACOSX"));
    for e in walkdir::WalkDir::new(root).into_iter().filter_entry(|e| !hidden(e)) {
        let e = e?;
        if !e.file_type().is_file() {
            continue;
        }
        let Some(path) = fsx::rel_str(root, e.path()).and_then(|p| paths::clean(&p)) else {
            out.refused += 1;
            continue;
        };
        if out.entries.len() >= MAX_ENTRIES {
            return Err(Error::invalid(format!("{} holds too many files", root.display())));
        }
        let size = e.metadata()?.len();
        out.entries.push(Entry {
            path: path.into(),
            size,
            packed: size,
            crc: None,
            offset: 0,
            method: CompressionMethod::Stored,
            encrypted: false,
        });
    }
    Ok(out)
}

/// Find the folder with `pack.mcmeta`, or failing that with `assets/`, and tell the layout.
fn find_root(entries: &[Entry], problems: &mut Vec<String>) -> (String, Layout) {
    let root_of = |suffix: &str| -> Vec<&str> {
        let mut dirs: Vec<&str> = entries
            .iter()
            .filter_map(|e| e.path.strip_suffix(suffix))
            .filter(|d| (d.is_empty() || d.ends_with('/')) && !d.starts_with("__MACOSX/"))
            .collect();
        dirs.sort_by_key(|d| (d.matches('/').count(), *d));
        dirs
    };
    let metas = root_of("pack.mcmeta");
    if let Some(first) = metas.first() {
        let depth = first.matches('/').count();
        if metas.iter().filter(|d| d.matches('/').count() == depth).count() > 1 {
            problems.push(format!("This archive holds several packs. Only {} is used", first.trim_end_matches('/')));
        }
        return (first.to_string(), Layout::Resource);
    }
    let mut assets: Vec<&str> = entries
        .iter()
        .filter(|e| !e.path.starts_with("__MACOSX/"))
        .filter_map(|e| {
            if e.path.starts_with("assets/") {
                Some("")
            } else {
                e.path.split_once("/assets/").map(|(d, _)| &e.path[..=d.len()])
            }
        })
        .collect();
    assets.sort_by_key(|d| (d.matches('/').count(), *d));
    if let Some(dir) = assets.first() {
        return (dir.to_string(), Layout::Resource);
    }
    if let Some(dir) = root_of("manifest.json").first() {
        return (dir.to_string(), Layout::Bedrock);
    }
    for mark in ["terrain.png", "pack.txt", "textures/blocks/stone.png", "gui/items.png"] {
        if let Some(dir) = root_of(mark).first() {
            return (dir.to_string(), Layout::LegacyTexture);
        }
    }
    problems.push("This file does not look like a resource pack".into());
    (String::new(), Layout::Resource)
}

#[cfg(test)]
pub(crate) mod fixture {
    //! Packs generated for tests.

    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    pub fn zip_with(path: &Path, files: &[(&str, &[u8])], method: CompressionMethod) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, bytes) in files {
            w.start_file(*name, SimpleFileOptions::default().compression_method(method)).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    pub fn zip(path: &Path, files: &[(&str, &[u8])]) {
        zip_with(path, files, CompressionMethod::Deflated);
    }

    pub fn folder(path: &Path, files: &[(&str, &[u8])]) {
        for (name, bytes) in files {
            fsx::write_atomic(&path.join(name), bytes).unwrap();
        }
    }

    /// `pack.mcmeta` with only a format number.
    pub fn meta(format: u32) -> Vec<u8> {
        json!({"pack": {"pack_format": format, "description": "Test"}}).to_string().into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;

    fn names(p: &Pack) -> Vec<&str> {
        p.entries().iter().map(|e| &*e.path).collect()
    }

    #[test]
    fn zip_and_folder_read_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![7u8; 300_000];
        let m = meta(34);
        let files: [(&str, &[u8]); 4] = [
            ("pack.mcmeta", &m),
            ("assets/minecraft/a.txt", b"hello"),
            ("assets/minecraft/big.bin", &big),
            ("assets/minecraft/empty", b""),
        ];
        zip(&dir.path().join("a.zip"), &files);
        zip_with(&dir.path().join("s.zip"), &files, CompressionMethod::Stored);
        folder(&dir.path().join("f"), &files);
        for n in ["a.zip", "s.zip", "f"] {
            let p = Pack::open(&dir.path().join(n)).unwrap();
            assert_eq!(names(&p).len(), 4, "{n}");
            for (name, bytes) in files {
                let i = p.find(name).unwrap();
                assert_eq!(p.read(i).unwrap(), bytes, "{n} {name}");
                assert_eq!(p.head(i, 3).unwrap(), &bytes[..bytes.len().min(3)], "{n} {name}");
                assert_eq!(p.checksum(i).unwrap(), crc32(bytes));
            }
            assert!(p.has_meta && p.problems.is_empty());
        }
    }

    #[test]
    fn nested_roots() {
        let dir = tempfile::tempdir().unwrap();
        let m = meta(34);
        let z = dir.path().join("n.zip");
        zip(
            &z,
            &[
                ("__MACOSX/My Pack/pack.mcmeta", b"x"),
                ("My Pack/pack.mcmeta", &m),
                ("My Pack/assets/minecraft/a.png", b"1"),
                ("notes.txt", b""),
            ],
        );
        let p = Pack::open(&z).unwrap();
        assert_eq!((p.nested_in.as_str(), names(&p)), ("My Pack/", vec!["assets/minecraft/a.png", "pack.mcmeta"]));

        zip(&z, &[("x/y/assets/minecraft/a.png", b"1")]);
        let p = Pack::open(&z).unwrap();
        assert_eq!(p.nested_in, "x/y/");
        assert!(!p.has_meta && p.problems[0].contains("no pack.mcmeta"));

        zip(&z, &[("A/pack.mcmeta", &m), ("B/pack.mcmeta", &m)]);
        assert!(Pack::open(&z).unwrap().problems[0].contains("several packs"));

        folder(&dir.path().join("outer"), &[("inner/pack.mcmeta", &m), ("inner/assets/minecraft/a.png", b"1")]);
        assert_eq!(names(&Pack::open(&dir.path().join("outer")).unwrap()).len(), 2);
        std::fs::create_dir_all(dir.path().join("nothing/here")).unwrap();
        assert!(Pack::open(&dir.path().join("nothing")).is_err());
    }

    #[test]
    fn other_kinds_of_pack() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("o.zip");
        zip(&z, &[("terrain.png", b"1"), ("pack.txt", b"old"), ("gui/items.png", b"")]);
        assert_eq!(Pack::open(&z).unwrap().layout, Layout::LegacyTexture);
        zip(&z, &[("textures/blocks/stone.png", b"1")]);
        assert_eq!(Pack::open(&z).unwrap().layout, Layout::LegacyTexture);
        zip(&z, &[("manifest.json", b"{}"), ("textures/blocks/stone.png", b"1")]);
        assert_eq!(Pack::open(&z).unwrap().layout, Layout::Bedrock);
        std::fs::write(&z, b"not a zip").unwrap();
        assert!(Pack::open(&z).unwrap_err().message.contains("not a valid zip"));
    }

    #[test]
    fn overlays_replace_and_add() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("o.zip");
        let m = json!({"pack": {"pack_format": 34, "description": ""}, "overlays": {"entries": [
            {"directory": "one", "formats": [30, 40]}, {"directory": "two", "formats": [34, 50]}]}})
        .to_string();
        zip(
            &z,
            &[
                ("pack.mcmeta", m.as_bytes()),
                ("assets/minecraft/a", b"base"),
                ("assets/minecraft/b", b"base"),
                ("one/assets/minecraft/a", b"one"),
                ("one/assets/minecraft/c", b"one"),
                ("two/assets/minecraft/a", b"two"),
            ],
        );
        let p = Pack::open(&z).unwrap();
        let view = |t: Option<u32>| -> Vec<(String, String)> {
            let t = t.map(|m| Format::new(m, 0));
            let v = p.view(t);
            for (path, i) in &v {
                assert_eq!(p.resolve(path, t), Some(*i), "both ways of looking agree");
            }
            v.iter()
                .map(|(n, i)| {
                    (n.trim_start_matches("assets/minecraft/").into(), String::from_utf8(p.read(*i).unwrap()).unwrap())
                })
                .collect()
        };
        let own = |l: &[(&str, &str)]| l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(view(None), own(&[("a", "base"), ("b", "base")]));
        assert_eq!(view(Some(30)), own(&[("a", "one"), ("b", "base"), ("c", "one")]));
        assert_eq!(view(Some(34)), own(&[("a", "two"), ("b", "base"), ("c", "one")]));
        assert_eq!(view(Some(50)), own(&[("a", "two"), ("b", "base")]));
    }

    #[test]
    fn hostile_archives() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("evil.zip");
        let m = meta(34);
        zip(
            &z,
            &[
                ("pack.mcmeta", &m),
                ("../../evil.txt", b"x"),
                ("/abs.txt", b"x"),
                ("C:/x.txt", b"x"),
                ("assets/minecraft/../../../x", b"x"),
                ("assets/minecraft/ok.png", b"ok"),
            ],
        );
        let p = Pack::open(&z).unwrap();
        assert_eq!(names(&p), ["assets/minecraft/ok.png", "pack.mcmeta"]);
        assert_eq!(p.refused, 4);

        // A bomb: 65 MiB of zeros in about 65 KiB.
        let mut w = zip::ZipWriter::new(File::create(&z).unwrap());
        w.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut w, &m).unwrap();
        w.start_file("assets/minecraft/bomb.png", zip::write::SimpleFileOptions::default()).unwrap();
        let zeros = vec![0u8; 1024 * 1024];
        (0..65).for_each(|_| std::io::Write::write_all(&mut w, &zeros).unwrap());
        w.finish().unwrap();
        let p = Pack::open(&z).unwrap();
        let i = p.find("assets/minecraft/bomb.png").unwrap();
        assert!(p.read(i).unwrap_err().message.contains("too large"));
        assert_eq!(p.head(i, 33).unwrap(), [0; 33]);

        // Cut the file in the middle of the data: the directory is gone, so it must fail cleanly.
        let bytes = std::fs::read(&z).unwrap();
        std::fs::write(&z, &bytes[..bytes.len() / 2]).unwrap();
        assert!(Pack::open(&z).is_err());
    }

    #[test]
    fn protected_packs_with_false_checksums_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("p.zip");
        let m = meta(34);
        zip(&z, &[("pack.mcmeta", &m), ("assets/minecraft/a.png", b"content")]);
        let mut bytes = std::fs::read(&z).unwrap();
        // Wipe the CRC and lie about the size in every central directory record.
        let mut at = 0;
        while let Some(p) = bytes[at..].windows(4).position(|w| w == b"PK\x01\x02") {
            at += p;
            bytes[at + 16..at + 20].fill(0);
            bytes[at + 24..at + 28].copy_from_slice(&5u32.to_le_bytes());
            at += 4;
        }
        std::fs::write(&z, &bytes).unwrap();
        let p = Pack::open(&z).unwrap();
        let i = p.find("assets/minecraft/a.png").unwrap();
        assert_eq!(p.read(i).unwrap(), b"content");
        assert_eq!(p.entry(i).crc, None);
        assert_eq!(p.checksum(i).unwrap(), crc32(b"content"));
        assert!(p.has_meta);
    }
}
