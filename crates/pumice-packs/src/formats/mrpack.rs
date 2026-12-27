//! Modrinth's `.mrpack`. Rules: docs/research/content-sources.md, section 1.6.

use crate::model::*;
use crate::util::{clean_path, content_kind, split_disabled};
use pumice_base::content::Origin;
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::store::is_sha1;
use pumice_base::zipx::{self, FileArchive};
use std::collections::BTreeMap;

pub const INDEX: &str = "modrinth.index.json";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format_version: u32,
    pub game: String,
    pub version_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub files: Vec<IndexFile>,
    pub dependencies: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexFile {
    pub path: String,
    pub hashes: Hashes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Env>,
    pub downloads: Vec<String>,
    pub file_size: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hashes {
    #[serde(default)]
    pub sha1: String,
    #[serde(default)]
    pub sha512: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Env {
    #[serde(default = "required")]
    pub client: String,
    #[serde(default = "required")]
    pub server: String,
}

fn required() -> String {
    "required".into()
}

pub fn read(zip: &mut FileArchive) -> Result<Pack> {
    let index: Index = zipx::read_json(zip, INDEX)?.ctx("The pack has no index")?;
    if index.format_version != 1 {
        return Err(Error::unsupported(format!(
            "This pack uses version {} of the format, which this launcher does not know",
            index.format_version
        ))
        .hint("Update the launcher."));
    }
    if index.game != "minecraft" {
        return Err(Error::unsupported(format!("This pack is for {}, not for Minecraft", index.game)));
    }
    let mut p = Pack::new(PackFormat::Mrpack, index.name);
    p.link.version = Some(index.version_id.clone());
    p.version = Some(index.version_id);
    p.summary = index.summary.unwrap_or_default();
    p.layers = vec!["overrides/".into(), "client-overrides/".into()];
    for (key, version) in index.dependencies {
        let kind = match key.as_str() {
            "minecraft" => {
                p.mc_version = version;
                continue;
            }
            "forge" => LoaderKind::Forge,
            "neoforge" => LoaderKind::Neoforge,
            "fabric-loader" => LoaderKind::Fabric,
            "quilt-loader" => LoaderKind::Quilt,
            _ => {
                p.warnings.push(text!(
                    "packs.warn.dependency",
                    "The pack also needs {name} {version}, which this launcher cannot install",
                    name = key,
                    version = version
                ));
                continue;
            }
        };
        p.loader = Some(Loader { kind, version });
    }
    if p.mc_version.is_empty() {
        return Err(Error::corrupt("The pack does not say which Minecraft version it is for"));
    }
    if let Some(l) = &mut p.loader {
        l.version = crate::util::loader_version(l.kind, &p.mc_version, &l.version);
    }
    for f in index.files {
        let path = clean_path(&f.path)?;
        let client = f.env.as_ref().map_or("required", |e| e.client.as_str());
        if client == "unsupported" {
            continue;
        }
        if !is_sha1(&f.hashes.sha1) || f.hashes.sha512.len() != 128 || !f.hashes.sha512.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::corrupt(format!("The pack gives no valid checksum for {path}")));
        }
        if f.downloads.is_empty() {
            return Err(Error::corrupt(format!("The pack does not say where to get {path}")));
        }
        let (path, enabled) = split_disabled(&path);
        let mut file = PackFile::new(path);
        file.enabled = enabled;
        file.kind = content_kind(&file.path);
        file.optional = client == "optional";
        file.sha1 = Some(f.hashes.sha1.to_ascii_lowercase());
        file.sha512 = Some(f.hashes.sha512.to_ascii_lowercase());
        file.size = Some(f.file_size);
        if let Some(o) = f.downloads.iter().find_map(|u| origin_of(u)) {
            file.keys.push(key(&o.provider, &o.project_id));
            file.origin = Some(o);
        }
        file.urls = f.downloads;
        p.files.push(file);
    }
    Ok(p)
}

/// `https://cdn.modrinth.com/data/<project>/versions/<version>/<file>`
pub fn origin_of(url: &str) -> Option<Origin> {
    let rest = url.strip_prefix("https://cdn.modrinth.com/data/")?;
    let mut parts = rest.split('/');
    let (project, versions, version) = (parts.next()?, parts.next()?, parts.next()?);
    let id = |s: &str| s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric());
    (versions == "versions" && id(project) && id(version)).then(|| Origin {
        provider: "modrinth".into(),
        project_id: project.into(),
        version_id: version.into(),
        slug: None,
        url: Some(url.into()),
    })
}
