//! Asking the catalogues about files that a pack only names by id.

use crate::model::*;
use crate::util::{clean_path, content_kind};
use pumice_base::content::ContentKind;
use pumice_base::prelude::*;
use pumice_content::model::Version;
use pumice_content::source::{self, LocalFile};
use std::collections::HashMap;

/// Fill in names, checksums and addresses. Files nobody may hand out are marked as blocked.
pub async fn resolve(ctx: &Ctx, pack: &mut Pack) -> Result<()> {
    let mut by_provider: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, f) in pack.files.iter().enumerate() {
        let known = !f.path.is_empty() && (f.inline.is_some() || f.embedded.is_some() || (!f.urls.is_empty() && f.sha1.is_some()));
        if known || f.version.is_some() || f.blocked.is_some() {
            continue;
        }
        if let Some(o) = &f.origin {
            by_provider.entry(o.provider.clone()).or_default().push(i);
        }
    }
    for (provider, list) in by_provider {
        // A catalogue added by a plugin that this launcher does not have.
        let Ok(s) = source::get(ctx, &provider) else {
            list.iter().for_each(|i| pack.files[*i].blocked = Some(Blocked { reason: BlockReason::Gone, page: None }));
            continue;
        };
        let ids: Vec<(String, String)> =
            list.iter().filter_map(|i| pack.files[*i].origin.as_ref()).map(|o| (o.project_id.clone(), o.version_id.clone())).collect();
        let versions: HashMap<String, Version> = s.exact(ctx, &ids).await?.into_iter().map(|v| (v.id.clone(), v)).collect();
        let mut projects: Vec<String> = versions.values().map(|v| v.project_id.clone()).collect();
        projects.sort();
        projects.dedup();
        // The kind decides the folder, so without cards a resource pack would land among the mods.
        let cards: HashMap<_, _> = s.cards(ctx, &projects).await?.into_iter().map(|c| (c.project_id.clone(), c)).collect();
        for i in list {
            let f = &mut pack.files[i];
            let Some(o) = f.origin.clone() else { continue };
            let Some(v) = versions.get(&o.version_id) else {
                f.blocked = Some(Blocked { reason: BlockReason::Gone, page: page_of(&o.provider, &o.project_id) });
                continue;
            };
            let card = cards.get(&v.project_id);
            let kind = f.kind.or(card.map(|c| c.kind)).unwrap_or(ContentKind::Mod);
            fill(f, v, kind)?;
            if let (Some(c), Some(o)) = (card, f.origin.as_mut()) {
                o.slug = Some(c.slug.clone());
                f.name = c.title.clone();
            }
        }
    }
    borrow_from_modrinth(ctx, pack).await;
    Ok(())
}

fn page_of(provider: &str, project: &str) -> Option<String> {
    match provider {
        "modrinth" if !project.is_empty() => Some(format!("https://modrinth.com/project/{project}")),
        "curseforge" if !project.is_empty() => Some(format!("https://www.curseforge.com/projects/{project}")),
        _ => None,
    }
}

fn fill(f: &mut PackFile, v: &Version, kind: ContentKind) -> Result<()> {
    let file = v.primary().ctx("A version in the pack has no files")?;
    if f.path.is_empty() {
        let folder = kind.folder().unwrap_or("mods");
        f.path = clean_path(&format!("{folder}/{}", fsx::sanitize_filename(&file.name)))?;
    }
    let k = key(&v.provider, &v.project_id);
    if !f.keys.contains(&k) {
        f.keys.push(k);
    }
    if let Some(o) = &mut f.origin {
        o.project_id = v.project_id.clone();
        o.url = file.url.clone().filter(|_| v.provider != "curseforge");
    }
    let lower = |h: &Option<String>| h.as_ref().map(|h| h.to_ascii_lowercase());
    // What the pack says wins: it is what the author tested.
    f.sha1 = f.sha1.take().or(lower(&file.sha1));
    f.sha512 = f.sha512.take().or(lower(&file.sha512));
    f.size = f.size.or((file.size > 0).then_some(file.size));
    f.kind = Some(kind);
    if file.url.is_none() {
        f.blocked =
            Some(Blocked { reason: BlockReason::AuthorForbids, page: v.url.clone().or_else(|| page_of(&v.provider, &v.project_id)) });
    } else {
        f.version = Some(v.clone());
    }
    Ok(())
}

/// Authors who close CurseForge downloads often publish the very same file on Modrinth.
async fn borrow_from_modrinth(ctx: &Ctx, pack: &mut Pack) {
    let hashes: Vec<LocalFile> = pack
        .files
        .iter()
        .filter(|f| f.blocked.is_some())
        .filter_map(|f| Some(LocalFile { disk: PathBuf::new(), sha1: f.sha1.clone()?, kind: f.kind.unwrap_or(ContentKind::Mod) }))
        .filter(|f| !ctx.store.has(&f.sha1))
        .collect();
    let (false, Ok(modrinth)) = (hashes.is_empty(), source::get(ctx, "modrinth")) else { return };
    let found = match modrinth.identify(ctx, &hashes).await {
        Ok(f) => f,
        Err(e) => {
            tracing::info!("could not look for blocked files on Modrinth: {e}");
            return;
        }
    };
    for f in pack.files.iter_mut().filter(|f| f.blocked.is_some()) {
        let Some(v) = f.sha1.as_ref().and_then(|h| found.get(h)) else { continue };
        let Some(file) =
            v.files.iter().find(|x| x.sha1.as_deref().is_some_and(|h| f.sha1.as_deref().is_some_and(|w| h.eq_ignore_ascii_case(w))))
        else {
            continue;
        };
        let Some(url) = &file.url else { continue };
        f.urls = vec![url.clone()];
        f.sha512 = file.sha512.clone().or(f.sha512.take());
        f.origin = Some(pumice_base::content::Origin {
            provider: v.provider.clone(),
            project_id: v.project_id.clone(),
            version_id: v.id.clone(),
            slug: None,
            url: Some(url.clone()),
        });
        f.keys.push(key(&v.provider, &v.project_id));
        f.blocked = None;
    }
}

/// Kind for display, falling back to the folder.
pub fn kind_of(f: &PackFile) -> Option<ContentKind> {
    f.kind.or_else(|| content_kind(&f.path))
}
