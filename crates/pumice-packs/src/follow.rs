//! Followed instances: a group of friends keeps the same mods, and the "server" is any place that
//! can host one file.

use crate::formats::manifest::{MAX_MANIFEST, Manifest};
use crate::hosts;
use crate::merge::Keep;
use crate::packs::{self, InstallPackParams, UpdatePackParams};
use crate::share::{LeftOut, ShareInclude, yes};
use crate::source::PackSource;
use crate::util::TmpDir;
use futures_util::StreamExt;
use pumice_base::prelude::*;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublishParams {
    pub instance: String,
    /// File to write. Upload it anywhere that gives an https address, and replace it there whenever
    /// you publish again.
    pub path: PathBuf,
    #[serde(default)]
    pub name: Option<String>,
    /// Shown to the others. Defaults to today's date.
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub include: ShareInclude,
    #[serde(default = "yes")]
    pub identify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Published {
    pub path: PathBuf,
    pub files: u32,
    pub size: u64,
    pub root_hash: String,
    pub not_included: Vec<LeftOut>,
}

pub async fn publish(ctx: &Ctx, p: PublishParams) -> Result<Published> {
    let inst = ctx.instances.find(&p.instance)?;
    if !p.path.is_absolute() || p.path.is_dir() {
        return Err(Error::invalid("Choose the file to write"));
    }
    let version =
        p.version.filter(|v| !v.trim().is_empty()).unwrap_or_else(|| pumice_base::chrono::Utc::now().format("%Y-%m-%d").to_string());
    let name = p.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| inst.name.clone());
    let (mut m, not_included) = crate::export::standalone(ctx, &inst, name, version, &p.include, p.identify).await?;
    let path = p.path;
    fsx::blocking(move || {
        let bytes = m.seal()?;
        if bytes.len() as u64 > MAX_MANIFEST {
            return Err(Error::invalid("The manifest is too large to follow").hint("Include fewer settings files."));
        }
        fsx::write_atomic(&path, &bytes)?;
        Ok(Published { path, files: m.files.len() as u32, size: bytes.len() as u64, root_hash: m.root_hash, not_included })
    })
    .await
}

async fn fetch(ctx: &Ctx, url: &str) -> Result<Manifest> {
    let c = ctx.clone();
    let tmp = fsx::blocking(move || TmpDir::new(&c)).await?;
    let file = tmp.path().join("manifest.json");
    hosts::fetch_limited(ctx, url, &file, MAX_MANIFEST, &TaskCtx::silent()).await?;
    let m = fsx::blocking(move || Manifest::parse(&std::fs::read(&file)?)).await;
    drop(tmp);
    m.map_err(|e| {
        if e.code == ErrorCode::Corrupt { e.hint("The address must lead to the published file itself, not to a page about it.") } else { e }
    })
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FollowParams {
    /// https address of a published manifest.
    pub url: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
}

pub async fn follow(ctx: &Ctx, p: FollowParams) -> Result<TaskInfo> {
    let url = hosts::direct_url(&p.url);
    hosts::host_of(&url)?;
    let m = fetch(ctx, &url).await?;
    let source = PackSource { url: Some(url), ..Default::default() };
    packs::install(ctx, InstallPackParams { source, name: p.name.or(Some(m.name)), group: p.group, ..Default::default() })
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Followed {
    pub instance: String,
    pub name: String,
    pub url: String,
    /// The owner published something else since the last sync.
    pub has_update: bool,
    pub current_version: Option<String>,
    pub new_version: Option<String>,
    pub error: Option<Error>,
}

pub async fn check_one(ctx: &Ctx, inst: &Instance) -> Followed {
    let link = inst.pack.clone();
    let url = link.as_ref().and_then(|l| l.follow_url.clone()).unwrap_or_default();
    let got = fetch(ctx, &url).await;
    Followed {
        instance: inst.id.clone(),
        name: inst.name.clone(),
        url,
        has_update: got.as_ref().is_ok_and(|m| link.as_ref().and_then(|l| l.version_id.as_ref()) != Some(&m.root_hash)),
        current_version: link.and_then(|l| l.version),
        new_version: got.as_ref().ok().map(|m| m.version.clone()),
        error: got.err(),
    }
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CheckFollowedParams {
    /// Only this one. Omit to check all.
    pub instance: Option<String>,
}

pub async fn check(ctx: &Ctx, p: CheckFollowedParams) -> Result<Vec<Followed>> {
    let list = match p.instance {
        Some(i) => vec![ctx.instances.find(&i)?],
        None => ctx.instances.list(),
    };
    let list = list.into_iter().filter(|i| i.pack.as_ref().is_some_and(|l| l.follow_url.is_some()));
    let mut out: Vec<Followed> =
        futures_util::stream::iter(list).map(|i| async move { check_one(ctx, &i).await }).buffer_unordered(8).collect().await;
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncParams {
    pub instance: String,
    /// Only show what would change.
    pub dry_run: bool,
    /// Decisions about single files: `mine` or `pack`, by path.
    pub keep: HashMap<String, Keep>,
    pub allow_hosts: Vec<String>,
}

pub fn sync(ctx: &Ctx, p: SyncParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    if inst.pack.as_ref().is_none_or(|l| l.follow_url.is_none()) {
        return Err(Error::invalid(format!("{} does not follow anybody", inst.name)));
    }
    packs::update(
        ctx,
        UpdatePackParams { instance: inst.id.clone(), keep: p.keep, dry_run: p.dry_run, allow_hosts: p.allow_hosts, ..Default::default() },
    )
}
