//! Readers for every kind of pack file.

pub mod curseforge;
pub mod folder;
pub mod manifest;
pub mod mmc;
pub mod mrpack;

use crate::model::Pack;
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};

/// More than any real pack, small enough to stay out of trouble.
const MAX_ENTRIES: usize = 200_000;
const MAX_UNPACKED: u64 = 12 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024 * 1024;

/// Work out what an archive is and read it. Does not extract anything.
pub fn read(path: &Path) -> Result<Pack> {
    let mut zip = zipx::open(path).map_err(|e| {
        if e.code == ErrorCode::NotFound {
            e
        } else {
            Error::corrupt("This file is not a modpack: it is not a zip archive").hint("Use a .mrpack, .zip or .pumice file.")
        }
    })?;
    check_size(&mut zip, std::fs::metadata(path)?.len())?;
    let names: Vec<String> = zip.file_names().map(|n| n.map(|n| n.replace('\\', "/"))).collect::<std::result::Result<_, _>>()?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let has = |n: &str| names.iter().any(|x| x == n);
    let pack = if has("modrinth.index.json") {
        mrpack::read(&mut zip)?
    } else if has("pumice.json") {
        manifest::read_zip(&mut zip)?
    } else if has("manifest.json") && curseforge::is_manifest(&mut zip)? {
        curseforge::read(&mut zip)?
    } else if let Some(root) = root_with(&names, &["mmc-pack.json", "instance.cfg"]) {
        mmc::read_zip(&mut zip, &root, &stem)?
    } else if let Some(root) = root_with(&names, &["instance.json"])
        && let Some(p) = folder::read_atlauncher(&mut zip, &names, &root)?
    {
        p
    } else {
        folder::read(&mut zip, &names, &stem)?
    };
    check(&pack)?;
    Ok(pack)
}

fn check_size(zip: &mut FileArchive, packed: u64) -> Result<()> {
    if zip.len() > MAX_ENTRIES {
        return Err(Error::corrupt("The archive has too many files to be a modpack"));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        total = total.saturating_add(zip.by_index_raw(i)?.size());
    }
    // Text compresses about 20 times; hundreds of times over a gigabyte is a trap.
    if total > MAX_UNPACKED || (total > 1024 * 1024 * 1024 && total / packed.max(1) > 200) {
        return Err(Error::corrupt("The archive would unpack to an absurd size, so it was not opened"));
    }
    Ok(())
}

/// Sanity of the parsed manifest, whatever the format.
pub fn check(p: &Pack) -> Result<()> {
    if p.files.len() > MAX_FILES {
        return Err(Error::corrupt("The pack lists too many files"));
    }
    let mut total = 0u64;
    for f in &p.files {
        let size = f.size.unwrap_or(0);
        if size > MAX_FILE {
            return Err(Error::corrupt(format!("{} says it is {} GB large, which cannot be right", f.name, size >> 30)));
        }
        total = total.saturating_add(size);
    }
    if total > MAX_DOWNLOAD {
        return Err(Error::corrupt("The pack asks for an absurd amount of downloads"));
    }
    if p.name.trim().is_empty() {
        return Err(Error::corrupt("The pack has no name"));
    }
    if p.mc_version.len() > 64 || p.mc_version.contains(['/', '\\', ':']) || p.mc_version.contains("..") {
        return Err(Error::corrupt("The pack names an impossible Minecraft version"));
    }
    if let Some(l) = &p.loader
        && (l.version.len() > 64 || !l.version.chars().all(|c| c.is_ascii_alphanumeric() || ".-+_".contains(c)) || l.version.contains(".."))
    {
        return Err(Error::corrupt("The pack names an impossible loader version"));
    }
    Ok(())
}

/// The folder, at most two levels deep, that holds one of `files`. `""` is the root.
fn root_with(names: &[String], files: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|n| {
            let (dir, file) = n.rsplit_once('/').map_or(("", n.as_str()), |(d, f)| (d, f));
            (files.contains(&file) && dir.split('/').count() <= 2).then(|| if dir.is_empty() { String::new() } else { format!("{dir}/") })
        })
        .min_by_key(|d| (d.matches('/').count(), d.clone()))
}
