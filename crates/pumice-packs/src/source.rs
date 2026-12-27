//! Turning what the user gave (a file, an address, a code, a project) into a pack that was read.

use crate::formats::{
    self,
    manifest::{MAX_MANIFEST, Manifest},
};
use crate::model::*;
use crate::util::TmpDir;
use crate::{hosts, share};
use pumice_base::content::ContentKind;
use pumice_base::instance::PackLink;
use pumice_base::prelude::*;
use pumice_content::source as catalogue;

/// Largest archive accepted from an address without a checksum.
const MAX_ARCHIVE: u64 = 4 * 1024 * 1024 * 1024;

/// Where a pack comes from. Fill in exactly one of `path`, `url`, `code` or `provider` + `project`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct PackSource {
    /// A file on this computer.
    pub path: Option<PathBuf>,
    /// An https address of a pack file or of a followed manifest. Pages of modpacks on Modrinth and
    /// CurseForge work too.
    pub url: Option<String>,
    /// A share code, or a `pumice://share/` link.
    pub code: Option<String>,
    pub provider: Option<String>,
    pub project: Option<String>,
    /// Version id. Omit it for the newest stable one.
    pub version: Option<String>,
}

pub struct Opened {
    pub pack: Pack,
    pub archive: Option<PathBuf>,
    /// Keeps a downloaded archive alive.
    _tmp: Option<TmpDir>,
}

impl PackSource {
    /// Recognise links that name something better than a file.
    pub fn normal(mut self) -> Result<Self> {
        if let Some(u) = self.url.take() {
            let u = u.trim().to_string();
            if u.starts_with("pumice://") {
                self.code = Some(u);
            } else if let Some((provider, project, version)) = pack_page(&u) {
                (self.provider, self.project) = (Some(provider), Some(project));
                self.version = self.version.or(version);
            } else {
                self.url = Some(hosts::direct_url(&u));
            }
        }
        let given = [self.path.is_some(), self.url.is_some(), self.code.is_some(), self.project.is_some()].iter().filter(|x| **x).count();
        if given != 1 {
            return Err(Error::invalid("Give one source for the pack: a file, an address, a code or a project"));
        }
        if self.project.is_some() && self.provider.is_none() {
            return Err(Error::invalid("The project needs a provider, for example \"modrinth\""));
        }
        Ok(self)
    }

    /// A name to show until the pack has been read.
    pub fn hint(&self) -> String {
        let file = |s: &str| {
            s.split(['?', '#'])
                .next()
                .and_then(|s| s.rsplit(['/', '\\']).next())
                .map(|s| s.rsplit_once('.').map_or(s, |(a, _)| a).to_string())
        };
        let name = match (&self.path, &self.url) {
            (Some(p), _) => p.file_stem().map(|s| s.to_string_lossy().into_owned()),
            (_, Some(u)) => file(u),
            _ => self.project.clone().filter(|p| self.provider.as_deref() == Some("modrinth") && p.len() != 8),
        };
        name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Modpack".into())
    }
}

/// `https://modrinth.com/modpack/<slug>[/version/<id>]` and
/// `https://www.curseforge.com/minecraft/modpacks/<slug>[/files/<id>]`.
fn pack_page(u: &str) -> Option<(String, String, Option<String>)> {
    let url = url::Url::parse(u).ok()?;
    let parts: Vec<&str> = url.path_segments()?.collect();
    match (url.host_str()?.trim_start_matches("www."), parts.as_slice()) {
        ("modrinth.com", ["modpack", slug, rest @ ..]) => {
            let version = rest.strip_prefix(&["version"]).and_then(|r| r.first()).filter(|v| v.len() == 8);
            Some(("modrinth".into(), slug.to_string(), version.map(|v| v.to_string())))
        }
        ("curseforge.com", ["minecraft", "modpacks", slug, rest @ ..]) => {
            let version = rest.strip_prefix(&["files"]).and_then(|r| r.first()).filter(|v| v.parse::<u32>().is_ok());
            Some(("curseforge".into(), slug.to_string(), version.map(|v| v.to_string())))
        }
        _ => None,
    }
}

/// Read the pack, downloading its archive when it is not on this computer.
pub async fn open(ctx: &Ctx, src: &PackSource, task: &TaskCtx) -> Result<Opened> {
    let src = src.clone().normal()?;
    if let Some(path) = src.path {
        return fsx::blocking(move || open_file(path, None)).await;
    }
    if let Some(code) = src.code {
        return Ok(Opened { pack: share::decode(&code)?.into_pack()?, archive: None, _tmp: None });
    }
    if let Some(url) = src.url {
        let c = ctx.clone();
        let tmp = fsx::blocking(move || TmpDir::new(&c)).await?;
        let file =
            tmp.path().join(format!("{}.zip", fsx::sanitize_filename(&PackSource { url: Some(url.clone()), ..Default::default() }.hint())));
        hosts::fetch_limited(ctx, &url, &file, MAX_ARCHIVE, task).await?;
        let mut o = fsx::blocking(move || open_file(file, Some(tmp))).await?;
        if o.archive.is_none() {
            o.pack.link.follow_url = Some(url);
        } else {
            o.pack.link.provider = "url".into();
        }
        return Ok(o);
    }
    let (provider, project) = (src.provider.unwrap_or_default(), src.project.unwrap_or_default());
    let s = catalogue::get(ctx, &provider)?;
    let version = match &src.version {
        Some(v) => s.exact(ctx, &[(project.clone(), v.clone())]).await?.pop(),
        None => {
            let project = match provider.as_str() {
                // Version lists need the number, and links carry the name.
                "curseforge" if project.parse::<u32>().is_err() => {
                    pumice_content::curseforge::by_slug(ctx, &project, Some(ContentKind::Modpack)).await?.project_id
                }
                _ => project.clone(),
            };
            catalogue::best(s.versions(ctx, &project, &Default::default()).await?)
        }
    }
    .ctx("That version of the modpack does not exist any more")?;
    let card = s.cards(ctx, std::slice::from_ref(&version.project_id)).await.ok().and_then(|c| c.into_iter().next());
    if card.as_ref().is_some_and(|c| c.kind != ContentKind::Modpack) {
        return Err(Error::invalid("That project is not a modpack").hint("Add it to an instance instead."));
    }
    let mut d = s.prepare(ctx, &version).await?;
    catalogue::check_hosts(&d, &s.download_hosts())?;
    let sha1 = version
        .primary()
        .and_then(|f| f.sha1.clone())
        .map(|h| h.to_ascii_lowercase())
        .ctx("The catalogue gives no checksum for this pack")?;
    // In the store, so that looking at a pack and then installing it downloads it once.
    d.dest = ctx.store.path(&sha1);
    ctx.net.fetch_all(vec![d.clone()], task).await?;
    let mut o = fsx::blocking(move || open_file(d.dest, None)).await?;
    let title = card.map(|c| c.title).unwrap_or(o.pack.name.clone());
    o.pack.link = PackLink {
        provider,
        project_id: Some(version.project_id.clone()),
        version_id: Some(version.id.clone()),
        name: title.clone(),
        version: Some(version.number.clone()),
        follow_url: None,
    };
    o.pack.name = title;
    Ok(o)
}

fn open_file(path: PathBuf, tmp: Option<TmpDir>) -> Result<Opened> {
    use std::io::Read;
    if path.is_dir() {
        return Err(
            Error::invalid("That is a folder, not a pack file").hint("To bring over an instance of another launcher, use the importer.")
        );
    }
    let mut head = Vec::new();
    std::fs::File::open(&path).with_ctx(|| format!("Opening {}", path.display()))?.take(64).read_to_end(&mut head)?;
    if String::from_utf8_lossy(&head).trim_start_matches('\u{feff}').trim_start().starts_with('{') {
        if std::fs::metadata(&path)?.len() > MAX_MANIFEST {
            return Err(Error::denied("The manifest is too large"));
        }
        let pack = Manifest::parse(&std::fs::read(&path)?)?.into_pack(PackFormat::Pumice)?;
        formats::check(&pack)?;
        return Ok(Opened { pack, archive: None, _tmp: tmp });
    }
    let pack = formats::read(&path)?;
    Ok(Opened { pack, archive: Some(path), _tmp: tmp })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let n = |u: &str| PackSource { url: Some(u.into()), ..Default::default() }.normal().unwrap();
        let p = n("https://modrinth.com/modpack/fabulously-optimized/version/abcd1234");
        assert_eq!(
            (p.provider.as_deref(), p.project.as_deref(), p.version.as_deref()),
            (Some("modrinth"), Some("fabulously-optimized"), Some("abcd1234"))
        );
        assert_eq!(n("https://www.curseforge.com/minecraft/modpacks/x/files/12").version.as_deref(), Some("12"));
        assert!(n("pumice://share/PMC1-x").code.is_some());
        assert_eq!(n("https://example.com/My%20Pack.mrpack?x=1").hint(), "My%20Pack");
        assert!(PackSource::default().normal().is_err());
        assert!(PackSource { path: Some("a".into()), code: Some("b".into()), ..Default::default() }.normal().is_err());
    }
}
