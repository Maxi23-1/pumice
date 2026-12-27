//! `pumice.json`: a manifest that rebuilds an instance exactly. The schema is described in the
//! README of this crate. It travels inside a `.pumice` zip, or alone as a followed instance.

use crate::model::*;
use crate::privacy::safe_jvm_args;
use crate::util::{clean_path, content_kind};
use base64::{Engine, engine::general_purpose::STANDARD};
use pumice_base::content::{ContentKind, Origin};
use pumice_base::instance::{GameKind, Loader};
use pumice_base::prelude::*;
use pumice_base::store::is_sha1;
use pumice_base::zipx::{self, FileArchive};
use sha2::{Digest, Sha256};

pub const INDEX: &str = "pumice.json";
/// Where embedded files sit inside the zip.
pub const FILES: &str = "files/";
/// Largest manifest accepted from the internet, inline files included.
pub const MAX_MANIFEST: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Always `pumice`.
    pub format: String,
    pub format_version: u32,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    pub instance: Spec,
    /// Sorted by path.
    pub files: Vec<File>,
    /// Files of the original that nobody else can download.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_included: Vec<String>,
    /// SHA-256 of this document without this field, keys sorted, no white space.
    #[serde(default)]
    pub root_hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    #[serde(default)]
    pub game: GameKind,
    pub mc_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<Loader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_major: Option<u32>,
    /// `[min, max]` in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jvm_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jvm_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// `block:<name>`, an https address, or `file:<name>` for a picture inside the zip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub path: String,
    pub sha1: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha512: Option<String>,
    pub size: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ContentKind>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    /// The bytes are in the zip, under `files/`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub embedded: bool,
    /// The bytes themselves in base64, for small files of a followed instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}

/// JSON with sorted keys and no white space, so that any program computes the same hash.
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                canonical(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(x, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn hash_of(mut v: Value) -> String {
    if let Value::Object(m) = &mut v {
        m.shift_remove("rootHash");
    }
    let mut s = String::new();
    canonical(&v, &mut s);
    hex::encode(Sha256::digest(s.as_bytes()))
}

impl Manifest {
    /// Sort, hash and write.
    pub fn seal(&mut self) -> Result<Vec<u8>> {
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        self.root_hash = hash_of(serde_json::to_value(&*self)?);
        let mut out = serde_json::to_vec_pretty(self)?;
        out.push(b'\n');
        Ok(out)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let v: Value = serde_json::from_slice(bytes).map_err(|_| Error::corrupt("This is not a Pumice manifest"))?;
        if v["format"] != "pumice" {
            return Err(Error::corrupt("This is not a Pumice manifest"));
        }
        if v["formatVersion"].as_u64() != Some(1) {
            return Err(Error::unsupported("This file was made by a newer version of the launcher").hint("Update the launcher."));
        }
        let want = v["rootHash"].as_str().unwrap_or_default().to_ascii_lowercase();
        if want != hash_of(v.clone()) {
            return Err(Error::corrupt("The manifest was changed or damaged after it was made").hint("Ask for a new copy."));
        }
        Ok(serde_json::from_value(v)?)
    }

    pub fn into_pack(self, format: PackFormat) -> Result<Pack> {
        let mut p = Pack::new(format, self.name);
        p.link.provider = "pumice".into();
        p.link.version = Some(self.version.clone()).filter(|v| !v.is_empty());
        p.link.version_id = Some(self.root_hash);
        p.version = p.link.version.clone();
        p.summary = self.summary;
        let s = self.instance;
        (p.mc_version, p.loader, p.java_major) = (s.mc_version, s.loader, s.java_major);
        let (kept, mut refused) = safe_jvm_args(&s.jvm_args);
        // Pumice never writes these. They could point the game at other folders or a proxy.
        refused.extend(s.game_args);
        p.warnings.extend(super::mmc::left_out(&refused));
        p.setup = Setup {
            game: s.game,
            memory: s.memory.filter(|(a, b)| a <= b && *b <= 1024 * 1024),
            jvm_args: kept,
            jvm_preset: s.jvm_preset,
            game_args: vec![],
            width: s.width,
            height: s.height,
            look: pumice_base::instance::Look {
                icon: s.icon.filter(|i| i.starts_with("block:") || i.starts_with("https://")),
                color: s.color.filter(|c| is_color(c)),
                banner: None,
            },
            notes: s.notes,
            tags: s.tags,
        };
        if !self.not_included.is_empty() {
            p.warnings.push(text!("packs.warn.notIncluded", "Not included by the author: {list}", list = self.not_included.join(", ")));
        }
        for f in self.files {
            let path = clean_path(&f.path)?;
            if !is_sha1(&f.sha1) {
                return Err(Error::corrupt(format!("The manifest gives no valid checksum for {path}")));
            }
            let mut x = PackFile::new(path);
            if !f.name.is_empty() {
                x.name = f.name;
            }
            x.kind = f.kind.or_else(|| content_kind(&x.path));
            (x.sha1, x.sha512, x.size) = (Some(f.sha1.to_ascii_lowercase()), f.sha512, Some(f.size));
            (x.enabled, x.optional, x.urls) = (f.enabled, f.optional, f.urls);
            if let Some(o) = f.origin {
                x.keys.push(key(&o.provider, &o.project_id));
                x.origin = Some(o);
            }
            if f.embedded {
                x.embedded = Some(format!("{FILES}{}", f.path));
            }
            if let Some(d) = f.data {
                x.inline = Some(STANDARD.decode(d).map_err(|_| Error::corrupt(format!("{} is damaged in the manifest", x.path)))?);
            }
            if x.embedded.is_none() && x.inline.is_none() && x.urls.is_empty() && x.origin.is_none() {
                return Err(Error::corrupt(format!("The manifest does not say where to get {}", x.path)));
            }
            p.files.push(x);
        }
        Ok(p)
    }
}

pub fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn read_zip(zip: &mut FileArchive) -> Result<Pack> {
    let bytes = zipx::read_entry(zip, INDEX)?.ctx("The pack has no manifest")?;
    let m = Manifest::parse(&bytes)?;
    let icon = m.instance.icon.as_deref().and_then(|i| i.strip_prefix("file:")).map(str::to_string);
    let mut p = m.into_pack(PackFormat::Pumice)?;
    if let Some((name, ext)) = icon.as_deref().and_then(|n| Some((n, n.rsplit_once('.')?.1)))
        && matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "gif")
    {
        p.icon = zipx::read_entry(zip, name)?.filter(|b| b.len() < 4 << 20).map(|b| (ext.to_string(), b));
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        let file = |p: &str| File {
            path: p.into(),
            sha1: "a".repeat(40),
            sha512: None,
            size: 1,
            name: String::new(),
            kind: None,
            enabled: true,
            optional: false,
            origin: None,
            urls: vec![],
            embedded: false,
            data: Some("YQ==".into()),
        };
        Manifest {
            format: "pumice".into(),
            format_version: 1,
            name: "A".into(),
            version: "1".into(),
            summary: String::new(),
            instance: Spec { mc_version: "1.21.1".into(), ..Default::default() },
            files: vec![file("config/b"), file("config/a")],
            not_included: vec![],
            root_hash: String::new(),
        }
    }

    #[test]
    fn hash_ignores_layout_and_catches_changes() {
        let bytes = sample().seal().unwrap();
        assert_eq!(bytes, sample().seal().unwrap());
        let m = Manifest::parse(&bytes).unwrap();
        assert_eq!(m.files[0].path, "config/a");
        // Unknown fields of a later minor revision are part of the hash, not a reason to refuse.
        let compact = serde_json::to_vec(&serde_json::from_slice::<Value>(&bytes).unwrap()).unwrap();
        assert!(Manifest::parse(&compact).is_ok());
        let text = String::from_utf8(bytes).unwrap();
        assert!(Manifest::parse(text.replace("1.21.1", "1.21.2").as_bytes()).is_err());
        assert!(Manifest::parse(text.replace("\"formatVersion\": 1", "\"formatVersion\": 2").as_bytes()).is_err());
    }

    #[test]
    fn hostile_paths_are_refused() {
        for bad in ["../../x", "/x", "C:/x", "mods/../../x"] {
            let mut m = sample();
            m.files[0].path = bad.into();
            let bytes = m.seal().unwrap();
            assert!(Manifest::parse(&bytes).unwrap().into_pack(PackFormat::Pumice).is_err(), "{bad}");
        }
        let mut m = sample();
        m.instance.jvm_args = vec!["-javaagent:evil.jar".into(), "-XX:+UseZGC".into()];
        m.instance.icon = Some("file:../../x.png".into());
        let bytes = m.seal().unwrap();
        let p = Manifest::parse(&bytes).unwrap().into_pack(PackFormat::Pumice).unwrap();
        assert_eq!(p.setup.jvm_args, ["-XX:+UseZGC"]);
        assert_eq!((p.warnings.len(), p.setup.look.icon), (1, None));
    }
}
