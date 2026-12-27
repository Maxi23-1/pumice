//! Disk work after the downloads: natives, old asset layouts, checks.

use crate::meta::libraries::{LibFile, NativeFile};
use crate::meta::model::AssetIndex;
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_base::zipx;
use std::io::Read;

impl LibFile {
    pub fn download(&self, libraries: &Path) -> Result<Download> {
        let mut d =
            Download::new(&self.url, fsx::safe_join(libraries, &self.path)?).size(self.size).hash(self.sha1.clone().map(Hash::Sha1));
        // Mojang's server keeps most of what old loader repositories lost.
        if !self.url.starts_with("https://libraries.minecraft.net/") && self.sha1.is_some() {
            d = d.mirror(format!("https://libraries.minecraft.net/{}", self.path));
        }
        Ok(d)
    }
}

/// Unpack old style natives. Files that are already right are left alone: a running game keeps
/// them open, and on Windows an open library cannot be replaced.
pub fn extract_natives(natives: &[NativeFile], libraries: &Path, dest: &Path, redo: bool) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for n in natives {
        let mut zip = zipx::open(&fsx::safe_join(libraries, &n.lib.path)?)?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i)?;
            let name = e.name()?.replace('\\', "/");
            if name.ends_with('/')
                || e.is_symlink()
                || n.exclude.iter().any(|x| name.starts_with(x.as_str()))
                || name.starts_with("META-INF/")
            {
                continue;
            }
            let out = fsx::safe_join(dest, &name)?;
            if !redo && std::fs::metadata(&out).is_ok_and(|m| m.len() == e.size()) {
                continue;
            }
            let mut bytes = vec![];
            (&mut e).take(256 * 1024 * 1024).read_to_end(&mut bytes)?;
            if let Err(err) = fsx::write_atomic(&out, &bytes)
                && !std::fs::metadata(&out).is_ok_and(|m| m.len() == bytes.len() as u64)
            {
                return Err(err);
            }
        }
    }
    Ok(())
}

pub fn asset_downloads(index: &AssetIndex, objects: &Path) -> Result<Vec<Download>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(index.objects.len());
    for o in index.objects.values() {
        if !pumice_base::store::is_sha1(&o.hash) {
            return Err(Error::corrupt("The asset index is damaged"));
        }
        // Several names can share one object.
        if seen.insert(o.hash.as_str()) {
            let rel = format!("{}/{}", &o.hash[..2], o.hash);
            out.push(
                Download::new(format!("https://resources.download.minecraft.net/{rel}"), objects.join(&o.hash[..2]).join(&o.hash))
                    .size(o.size)
                    .sha1(&o.hash),
            );
        }
    }
    Ok(out)
}

/// Give old versions their assets by name. Hard links cost no space; a copy is the fallback for
/// file systems without them.
pub fn place_by_name(index: &AssetIndex, objects: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for (name, o) in &index.objects {
        let to = fsx::safe_join(dest, name)?;
        if std::fs::metadata(&to).is_ok_and(|m| m.len() == o.size) {
            continue;
        }
        let from = objects.join(o.hash.get(..2).unwrap_or_default()).join(&o.hash);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        if to.exists() {
            std::fs::remove_file(&to)?;
        }
        if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to).with_ctx(|| format!("Copying the asset {name}"))?;
        }
    }
    Ok(())
}

/// Libraries with a list of accepted checksums cannot be checked while downloading.
pub fn verify_any(libs: &[LibFile], libraries: &Path) -> Result<()> {
    for l in libs.iter().filter(|l| !l.any_sha1.is_empty()) {
        let file = fsx::safe_join(libraries, &l.path)?;
        let (got, _) = sha1_file(&file)?;
        if !l.any_sha1.iter().any(|s| s.eq_ignore_ascii_case(&got)) {
            let _ = std::fs::remove_file(&file);
            return Err(Error::corrupt(format!("{} does not match its checksum", l.path)).hint("Try again."));
        }
    }
    Ok(())
}

/// Refuse early instead of filling the disk halfway through a download.
pub fn check_space(root: &Path, downloads: &[Download]) -> Result<()> {
    let needed: u64 = downloads.iter().filter(|d| !d.is_present()).filter_map(|d| d.size).sum();
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else { return Ok(()) };
    let free = disks
        .iter()
        .filter(|d| root.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space());
    match free {
        // Leave room for what the install steps write.
        Some(free) if free < needed + 300 * 1024 * 1024 => Err(Error::io(format!(
            "There is not enough free disk space: {} MB are needed and {} MB are free",
            (needed >> 20) + 300,
            free >> 20
        ))
        .hint("Free some space, or move the data folder to another drive.")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natives_skip_metadata_and_survive_repeats() {
        let d = tempfile::tempdir().unwrap();
        let mut w = zipx::Writer::create(&d.path().join("lib/n.jar")).unwrap();
        for n in ["META-INF/MANIFEST.MF", "lwjgl64.dll", "sub/x.dll"] {
            w.add_bytes(n, n.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        let lib = LibFile { path: "n.jar".into(), url: String::new(), sha1: None, size: None, any_sha1: vec![] };
        let natives = [NativeFile { lib, exclude: vec!["sub/".into()] }];
        let out = d.path().join("out");
        for redo in [false, false, true] {
            extract_natives(&natives, &d.path().join("lib"), &out, redo).unwrap();
        }
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
        assert_eq!(std::fs::read(out.join("lwjgl64.dll")).unwrap(), b"lwjgl64.dll");
    }

    #[test]
    fn assets_by_name() {
        let d = tempfile::tempdir().unwrap();
        let hash = "a".repeat(40);
        std::fs::create_dir_all(d.path().join("objects/aa")).unwrap();
        std::fs::write(d.path().join("objects/aa").join(&hash), b"ogg").unwrap();
        let index: AssetIndex = serde_json::from_value(json!({
            "map_to_resources": true, "objects": {"sound/a.ogg": {"hash": hash, "size": 3}, "newsound/b.ogg": {"hash": hash, "size": 3}}
        }))
        .unwrap();
        assert_eq!(asset_downloads(&index, &d.path().join("objects")).unwrap().len(), 1, "one object, two names");
        place_by_name(&index, &d.path().join("objects"), &d.path().join("resources")).unwrap();
        assert_eq!(std::fs::read(d.path().join("resources/newsound/b.ogg")).unwrap(), b"ogg");
        let evil: AssetIndex = serde_json::from_value(json!({"objects": {"../x": {"hash": "a".repeat(40), "size": 3}}})).unwrap();
        assert!(place_by_name(&evil, &d.path().join("objects"), &d.path().join("resources")).is_err());
    }
}
