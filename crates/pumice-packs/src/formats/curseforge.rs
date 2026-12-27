//! CurseForge modpack zips. Files are ids only: a catalogue lookup turns them into names and
//! addresses.

use crate::model::*;
use crate::util::parse_loader_id;
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub minecraft: Minecraft,
    #[serde(default)]
    pub manifest_type: String,
    #[serde(default)]
    pub manifest_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub files: Vec<File>,
    #[serde(default = "overrides")]
    pub overrides: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Minecraft {
    pub version: String,
    #[serde(default)]
    pub mod_loaders: Vec<ModLoader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_ram: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ModLoader {
    pub id: String,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct File {
    #[serde(rename = "projectID")]
    pub project_id: u32,
    #[serde(rename = "fileID")]
    pub file_id: u32,
    #[serde(default = "yes")]
    pub required: bool,
}

fn overrides() -> String {
    "overrides".into()
}

fn yes() -> bool {
    true
}

/// `manifest.json` is a common name; look inside before believing it.
pub fn is_manifest(zip: &mut FileArchive) -> Result<bool> {
    let v: Option<Value> = zipx::read_json(zip, "manifest.json").unwrap_or(None);
    Ok(v.is_some_and(|v| v["manifestType"] == "minecraftModpack" || (v["minecraft"].is_object() && v["files"].is_array())))
}

pub fn read(zip: &mut FileArchive) -> Result<Pack> {
    let m: Manifest = zipx::read_json(zip, "manifest.json")?.ctx("The pack has no manifest")?;
    if m.manifest_type != "minecraftModpack" || m.manifest_version != 1 {
        return Err(Error::unsupported("This CurseForge file is not a modpack this launcher can read"));
    }
    let mut p = Pack::new(PackFormat::Curseforge, if m.name.is_empty() { "CurseForge pack".into() } else { m.name });
    p.version = Some(m.version).filter(|v| !v.is_empty());
    p.link.version = p.version.clone();
    // Some manifests end the version with a dot.
    p.mc_version = m.minecraft.version.trim_end_matches('.').to_string();
    if p.mc_version.is_empty() {
        return Err(Error::corrupt("The pack does not say which Minecraft version it is for"));
    }
    let loaders = &m.minecraft.mod_loaders;
    if let Some(l) = loaders.iter().find(|l| l.primary).or(loaders.first()) {
        match parse_loader_id(&l.id, Some(&p.mc_version)) {
            Some((loader, _)) => p.loader = Some(loader),
            None => return Err(Error::unsupported(format!("The pack uses the loader \"{}\", which is not supported", l.id))),
        }
    }
    p.setup.memory = m.minecraft.recommended_ram.filter(|r| (512..=65536).contains(r)).map(|r| (512, r));
    p.layers = vec![format!("{}/", crate::util::clean_path(&m.overrides)?)];
    p.files = m
        .files
        .into_iter()
        .map(|f| {
            let (project, file) = (f.project_id.to_string(), f.file_id.to_string());
            let mut x = PackFile::new(String::new()).with_origin("curseforge", &project, &file);
            x.name = format!("{project}/{file}");
            x.optional = !f.required;
            x
        })
        .collect();
    Ok(p)
}
