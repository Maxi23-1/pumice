//! Getting packages in: size-limited downloads and archives, and content hashes.

use pumice_base::prelude::*;
use sha2::{Digest, Sha256};
use std::io::Read;

const MAX_FILES: usize = 2000;

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let len = std::fs::metadata(path).with_ctx(|| format!("Reading {}", path.display()))?.len();
    if len > max {
        return Err(too_large(max));
    }
    std::fs::read(path).with_ctx(|| format!("Reading {}", path.display()))
}

fn too_large(max: u64) -> Error {
    Error::invalid(format!("The file is larger than the limit of {} MB", max / 1024 / 1024))
}

/// Plain http is accepted for this computer only, so that authors can test against a local server.
fn secure(url: &url::Url) -> bool {
    url.scheme() == "https" || (url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
}

/// Fetch a file the user or a signed index named.
pub async fn download(ctx: &Ctx, address: &str, max: u64) -> Result<Vec<u8>> {
    let insecure = || Error::invalid("Only https addresses can be used");
    if !secure(&url::Url::parse(address)?) {
        return Err(insecure());
    }
    let mut r = ctx.net.send(ctx.net.request(pumice_base::reqwest::Method::GET, address)).await?;
    if !secure(r.url()) {
        return Err(insecure());
    }
    if r.content_length().is_some_and(|n| n > max) {
        return Err(too_large(max));
    }
    let mut out = vec![];
    while let Some(chunk) = r.chunk().await? {
        if (out.len() + chunk.len()) as u64 > max {
            return Err(too_large(max));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Read a whole archive into memory. `max` limits the unpacked size, whatever the headers claim.
/// A single top-level folder, as made by "compress this folder", is stripped.
pub fn unzip_all(bytes: Vec<u8>, max: u64) -> Result<Vec<(String, Vec<u8>)>> {
    let dir = tempfile_dir()?;
    let path = dir.join("package.zip");
    std::fs::write(&path, bytes)?;
    let out = unzip_file(&path, max);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// `zipx` opens files, not buffers, so archives take a short trip through the system temp folder.
fn tempfile_dir() -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("pumice-{}-{}-{}", std::process::id(), now_ms(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn unzip_file(path: &Path, max: u64) -> Result<Vec<(String, Vec<u8>)>> {
    let mut zip = pumice_base::zipx::open(path).ctx("This is not a valid package")?;
    if zip.len() > MAX_FILES {
        return Err(Error::corrupt("The package has too many files"));
    }
    let mut out: Vec<(String, Vec<u8>)> = vec![];
    let mut left = max;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?.replace('\\', "/");
        if name.ends_with('/') || entry.is_symlink() || name.starts_with("__MACOSX/") {
            continue;
        }
        let clean = fsx::safe_join(Path::new(""), &name)?;
        let name = fsx::rel_str(Path::new(""), &clean).with_ctx(|| format!("Unsafe path: {name}"))?;
        let mut data = vec![];
        entry.take(left + 1).read_to_end(&mut data)?;
        left = left.checked_sub(data.len() as u64).ok_or_else(|| too_large(max))?;
        out.push((name, data));
    }
    let top = out.first().and_then(|(n, _)| n.split_once('/')).map(|(t, _)| format!("{t}/"));
    if let Some(top) = top
        && out.iter().all(|(n, _)| n.starts_with(&top))
    {
        for (n, _) in &mut out {
            *n = n[top.len()..].to_string();
        }
    }
    Ok(out)
}

/// Hash of every file of a folder, names included. Used to notice changes after the installation.
pub fn hash_tree(dir: &Path) -> Result<String> {
    let mut files = vec![];
    for e in walkdir::WalkDir::new(dir) {
        let e = e?;
        if e.file_type().is_file() {
            files.push((fsx::rel_str(dir, e.path()).unwrap_or_default(), e.into_path()));
        }
    }
    files.sort();
    let mut h = Sha256::new();
    for (name, path) in files {
        let bytes = std::fs::read(path)?;
        h.update((name.len() as u64).to_le_bytes());
        h.update(name.as_bytes());
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    Ok(hex::encode(h.finalize()))
}
