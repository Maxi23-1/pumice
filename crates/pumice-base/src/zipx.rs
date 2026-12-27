//! Safe zip helpers: no path traversal, no zip bombs.

use crate::error::{Error, Result, ResultExt};
use crate::fsx::safe_join;
use serde::de::DeserializeOwned;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;
use zip::ZipArchive;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Hard ceiling for a single extraction (16 GiB) and for a single in-memory read (256 MiB).
const MAX_TOTAL: u64 = 16 * 1024 * 1024 * 1024;
const MAX_READ: u64 = 256 * 1024 * 1024;

pub type FileArchive = ZipArchive<BufReader<File>>;

pub fn open(path: &Path) -> Result<FileArchive> {
    let f = File::open(path).with_ctx(|| format!("Opening {}", path.display()))?;
    ZipArchive::new(BufReader::new(f)).with_ctx(|| format!("Opening {}", path.display()))
}

/// Read one entry into memory. `Ok(None)` when it is not in the archive.
pub fn read_entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Option<Vec<u8>>> {
    let entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if entry.size() > MAX_READ {
        return Err(Error::corrupt(format!("{name} is too large")));
    }
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.take(MAX_READ + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_READ {
        return Err(Error::corrupt(format!("{name} is too large")));
    }
    Ok(Some(buf))
}

pub fn read_json<R: Read + Seek, T: DeserializeOwned>(zip: &mut ZipArchive<R>, name: &str) -> Result<Option<T>> {
    match read_entry(zip, name)? {
        Some(bytes) => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            Ok(Some(serde_json::from_slice(bytes).with_ctx(|| format!("Reading {name}"))?))
        }
        None => Ok(None),
    }
}

/// Extract entries under `prefix` into `dest`, stripping the prefix. `filter` receives the
/// stripped relative path. Returns the extracted relative paths.
pub fn extract_prefix<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    prefix: &str,
    dest: &Path,
    mut filter: impl FnMut(&str) -> bool,
) -> Result<Vec<String>> {
    let mut written = Vec::new();
    let mut budget = MAX_TOTAL;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.replace('\\', "/");
        let Some(rel) = name.strip_prefix(prefix) else { continue };
        if rel.is_empty() || !filter(rel) {
            continue;
        }
        let out = safe_join(dest, rel)?;
        if name.ends_with('/') {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if entry.is_symlink() {
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut f = BufWriter::new(File::create(&out).with_ctx(|| format!("Creating {}", out.display()))?);
        let n = std::io::copy(&mut (&mut entry).take(budget + 1), &mut f)?;
        f.flush()?;
        budget = budget.checked_sub(n).ok_or_else(|| Error::corrupt("The archive is suspiciously large"))?;
        written.push(rel.to_string());
    }
    Ok(written)
}

pub fn extract_all<R: Read + Seek>(zip: &mut ZipArchive<R>, dest: &Path) -> Result<Vec<String>> {
    extract_prefix(zip, "", dest, |_| true)
}

/// Thin writer that picks the right options for what it stores.
pub struct Writer {
    inner: ZipWriter<BufWriter<File>>,
}

impl Writer {
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let f = File::create(path).with_ctx(|| format!("Creating {}", path.display()))?;
        Ok(Self { inner: ZipWriter::new(BufWriter::new(f)) })
    }

    fn options(name: &str) -> SimpleFileOptions {
        // Already-compressed payloads are stored: deflating a jar again costs CPU and saves nothing.
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let stored = matches!(ext.as_str(), "jar" | "zip" | "png" | "ogg" | "webp" | "jpg" | "gz" | "mcpack");
        SimpleFileOptions::default()
            .large_file(true)
            .compression_method(if stored { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated })
            // Chunks are compressed already, but regions have padding that is worth squeezing out.
            .compression_level((ext == "mca").then_some(1))
    }

    pub fn add_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        self.inner.start_file(name, Self::options(name))?;
        self.inner.write_all(bytes)?;
        Ok(())
    }

    pub fn add_file(&mut self, name: &str, path: &Path) -> Result<u64> {
        let mut f = File::open(path).with_ctx(|| format!("Opening {}", path.display()))?;
        self.inner.start_file(name, Self::options(name))?;
        Ok(std::io::copy(&mut f, &mut self.inner)?)
    }

    pub fn finish(self) -> Result<()> {
        let mut out = self.inner.finish()?;
        out.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("a.zip");
        let mut w = Writer::create(&z).unwrap();
        w.add_bytes("overrides/config/a.txt", b"hello").unwrap();
        w.add_bytes("index.json", b"{\"a\":1}").unwrap();
        w.finish().unwrap();

        let mut zip = open(&z).unwrap();
        let v: serde_json::Value = read_json(&mut zip, "index.json").unwrap().unwrap();
        assert_eq!(v["a"], 1);
        assert!(read_entry(&mut zip, "nope").unwrap().is_none());
        let out = dir.path().join("out");
        assert_eq!(extract_prefix(&mut zip, "overrides/", &out, |_| true).unwrap(), ["config/a.txt"]);
        assert_eq!(std::fs::read(out.join("config/a.txt")).unwrap(), b"hello");

        let evil = dir.path().join("evil.zip");
        let mut w = Writer::create(&evil).unwrap();
        w.add_bytes("../evil.txt", b"x").unwrap();
        w.finish().unwrap();
        assert!(extract_all(&mut open(&evil).unwrap(), &out).is_err());
        assert!(!dir.path().join("evil.txt").exists());
    }
}
