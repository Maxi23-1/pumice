//! Projects the user wants to find again, shared by every instance.

use crate::curseforge;
use crate::model::SearchHit;
use crate::source::{self, SourceStatus};
use futures_util::future::join_all;
use parking_lot::Mutex;
use pumice_base::content::ContentKind;
use pumice_base::prelude::*;
use std::collections::HashMap;

/// Serialises changes to the file.
#[derive(Default)]
struct Gate(Mutex<()>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub provider: String,
    pub project_id: String,
    pub kind: ContentKind,
    /// Shown while offline. Not kept for CurseForge, whose terms only allow storing ids.
    #[serde(default)]
    pub title: String,
    /// Lists of projects come without their authors.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FavoriteItem {
    pub favorite: Favorite,
    /// Current card. Null when the source does not answer.
    pub hit: Option<SearchHit>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteParams {
    pub provider: String,
    pub project_id: String,
    pub kind: ContentKind,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnfavoriteParams {
    pub provider: String,
    pub project_id: String,
}

fn load(ctx: &Ctx) -> Result<Vec<Favorite>> {
    Ok(fsx::read_json_opt(&ctx.paths.root().join("favorites.json"))?.unwrap_or_default())
}

async fn change(ctx: &Ctx, f: impl FnOnce(&mut Vec<Favorite>) + Send + 'static) -> Result<Vec<Favorite>> {
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let gate = ctx.ext::<Gate>();
        let _held = gate.0.lock();
        let mut list = load(&ctx)?;
        f(&mut list);
        fsx::write_json(&ctx.paths.root().join("favorites.json"), &list)?;
        Ok(list)
    })
    .await
}

pub async fn add(ctx: &Ctx, p: FavoriteParams) -> Result<Vec<Favorite>> {
    let (title, author) = if p.provider == curseforge::ID { Default::default() } else { (p.title, p.author) };
    let new = Favorite { provider: p.provider, project_id: p.project_id, kind: p.kind, title, author, added_at: now_ms() };
    change(ctx, move |list| {
        list.retain(|f| !(f.provider == new.provider && f.project_id == new.project_id));
        list.insert(0, new);
    })
    .await
}

pub async fn remove(ctx: &Ctx, p: UnfavoriteParams) -> Result<Vec<Favorite>> {
    change(ctx, move |list| list.retain(|f| !(f.provider == p.provider && f.project_id == p.project_id))).await
}

pub async fn list(ctx: &Ctx) -> Result<Vec<FavoriteItem>> {
    let c = ctx.clone();
    let list = fsx::blocking(move || load(&c)).await?;
    let mut ids: HashMap<String, Vec<String>> = HashMap::new();
    for f in &list {
        ids.entry(f.provider.clone()).or_default().push(f.project_id.clone());
    }
    let answers = join_all(ids.into_iter().map(|(provider, ids)| async move {
        let s = source::get(ctx, &provider).ok().filter(|s| s.info(ctx).status == SourceStatus::Ready)?;
        s.cards(ctx, &ids).await.ok()
    }))
    .await;
    let mut cards: Vec<SearchHit> = answers.into_iter().flatten().flatten().collect();
    Ok(list
        .into_iter()
        .map(|favorite| {
            let at = cards.iter().position(|c| c.provider == favorite.provider && c.project_id == favorite.project_id);
            let mut hit = at.map(|i| cards.swap_remove(i));
            if let Some(h) = hit.as_mut().filter(|h| h.author.is_empty()) {
                h.author = favorite.author.clone();
            }
            FavoriteItem { hit, favorite }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeps_only_what_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let p = |provider: &str, id: &str| FavoriteParams {
            provider: provider.into(),
            project_id: id.into(),
            kind: ContentKind::Mod,
            title: "T".into(),
            author: "A".into(),
        };
        add(&ctx, p("none", "a")).await.unwrap();
        add(&ctx, p("curseforge", "1")).await.unwrap();
        let l = add(&ctx, p("none", "a")).await.unwrap();
        assert_eq!(l.iter().map(|f| (f.project_id.as_str(), f.title.as_str())).collect::<Vec<_>>(), [("a", "T"), ("1", "")]);
        remove(&ctx, UnfavoriteParams { provider: "curseforge".into(), project_id: "1".into() }).await.unwrap();
        let l = list(&ctx).await.unwrap();
        assert_eq!((l.len(), l[0].hit.is_none()), (1, true));
    }
}
