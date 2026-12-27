//! Every import is written down and can be taken back.

use super::{GlobalSettings, Launcher};
use crate::util::delete_instance;
use pumice_base::events::Event;
use pumice_base::prelude::*;
use pumice_base::settings::{GameDefaults, MemoryChoice};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU32, Ordering};

const STEPS: &[&str] =
    &["CREATE TABLE import_history (id TEXT PRIMARY KEY, at INTEGER NOT NULL, launcher TEXT NOT NULL, path TEXT NOT NULL,
     undone_at INTEGER, instances TEXT NOT NULL, settings TEXT)"];

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ImportedInstance {
    pub id: String,
    pub name: String,
    /// Where it came from; tells it from a later instance with the same id.
    #[serde(default)]
    pub source: String,
    /// State of the files right after the import.
    pub fingerprint: String,
    #[serde(default)]
    pub launches: u32,
}

/// Defaults before and after they were imported.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsChange {
    before: GameDefaults,
    after: GameDefaults,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportRecord {
    pub id: String,
    pub at: i64,
    pub launcher: Launcher,
    pub path: PathBuf,
    pub instances: Vec<ImportedInstance>,
    /// The import changed the launcher's default settings.
    pub settings: bool,
    pub undone_at: Option<i64>,
}

fn ready(ctx: &Ctx) -> Result<()> {
    ctx.db.migrate("packs", STEPS)
}

fn insert(ctx: &Ctx, l: Launcher, root: &Path, instances: &[ImportedInstance], settings: Option<&SettingsChange>) -> Result<String> {
    static N: AtomicU32 = AtomicU32::new(0);
    ready(ctx)?;
    let id = format!("import-{}-{}", now_ms(), N.fetch_add(1, Ordering::Relaxed));
    let settings = settings.map(serde_json::to_string).transpose()?;
    let row = (&id, now_ms(), l.id(), root.display().to_string(), serde_json::to_string(instances)?, settings);
    ctx.db.with(|c| {
        Ok(c.execute("INSERT INTO import_history(id, at, launcher, path, instances, settings) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", row)?)
    })?;
    Ok(id)
}

pub async fn record(ctx: &Ctx, l: Launcher, root: &Path, made: Vec<ImportedInstance>) -> Result<String> {
    let (ctx, root) = (ctx.clone(), root.to_path_buf());
    fsx::blocking(move || insert(&ctx, l, &root, &made, None)).await
}

type RawRow = (String, i64, String, String, Option<i64>, String, Option<String>);

fn rows(ctx: &Ctx, only: Option<&str>) -> Result<Vec<(ImportRecord, Option<SettingsChange>)>> {
    ready(ctx)?;
    let raw: Vec<RawRow> = ctx.db.with(|c| {
        let mut s = c.prepare("SELECT id, at, launcher, path, undone_at, instances, settings FROM import_history WHERE ?1 IS NULL OR id = ?1 ORDER BY at DESC, id DESC")?;
        let rows = s.query_map([only], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    })?;
    raw.into_iter()
        .map(|(id, at, launcher, path, undone_at, instances, settings)| {
            let change: Option<SettingsChange> = settings.map(|s| serde_json::from_str(&s)).transpose()?;
            let launcher = serde_json::from_value(Value::String(launcher))?;
            Ok((
                ImportRecord {
                    id,
                    at,
                    launcher,
                    path: path.into(),
                    instances: serde_json::from_str(&instances)?,
                    settings: change.is_some(),
                    undone_at,
                },
                change,
            ))
        })
        .collect()
}

pub async fn list(ctx: &Ctx) -> Result<Vec<ImportRecord>> {
    let ctx = ctx.clone();
    fsx::blocking(move || Ok(rows(&ctx, None)?.into_iter().map(|(r, _)| r).collect())).await
}

/// Names, sizes and dates of all files. Hashing gigabytes of worlds would take minutes.
pub fn fingerprint(game: &Path) -> Result<String> {
    let mut lines = vec![];
    for e in walkdir::WalkDir::new(game).min_depth(1) {
        let e = e?;
        if e.file_type().is_file() {
            let m = e.metadata()?;
            let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
            lines.push(format!("{}\0{}\0{at}", fsx::rel_str(game, e.path()).unwrap_or_default(), m.len()));
        }
    }
    lines.sort();
    let mut h = Sha256::new();
    lines.iter().for_each(|l| h.update(format!("{l}\n").as_bytes()));
    Ok(hex::encode(h.finalize()))
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct UndoParams {
    /// Id from `importers.history`.
    pub id: String,
    /// Also remove instances that were played or changed since.
    #[serde(default)]
    pub force: bool,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    /// Instances moved to the trash.
    pub removed: Vec<String>,
    /// Instances that were gone already.
    pub missing: Vec<String>,
    pub settings_restored: bool,
}

pub async fn undo(ctx: &Ctx, p: UndoParams) -> Result<UndoResult> {
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let (rec, settings) = rows(&ctx, Some(&p.id))?.pop().ctx("There is no import with that id")?;
        if rec.undone_at.is_some() {
            return Err(Error::conflict("That import was already undone"));
        }
        let mut out = UndoResult::default();
        let (mut here, mut changed) = (vec![], vec![]);
        for m in rec.instances {
            match ctx.instances.get(&m.id) {
                Ok(i) if i.imported_from.as_deref() == Some(&m.source) => {
                    if ctx.tasks.busy("", &m.id) {
                        return Err(Error::conflict(format!("Something is still working on {}", i.name)));
                    }
                    if i.launches != m.launches || fingerprint(&ctx.paths.game_dir(&m.id))? != m.fingerprint {
                        changed.push(i.name.clone());
                    }
                    here.push(m.id);
                }
                _ => out.missing.push(m.id),
            }
        }
        if !changed.is_empty() && !p.force {
            return Err(Error::conflict(format!("These instances were used or changed since the import: {}", changed.join(", ")))
                .key("error.importers.changed")
                .hint("Undo it anyway to move them to the trash with everything you did in them.")
                .details(json!({ "changed": changed })));
        }
        for id in here {
            delete_instance(&ctx, &id, p.permanent)?;
            out.removed.push(id);
        }
        if let Some(s) = settings {
            // Only when nobody touched them in between.
            if ctx.settings.get().game == s.after {
                ctx.settings.update(|x| x.game = s.before)?;
                ctx.events.emit(Event::SettingsChanged);
                out.settings_restored = true;
            }
        }
        ctx.db.with(|c| Ok(c.execute("UPDATE import_history SET undone_at = ?2 WHERE id = ?1", (&rec.id, now_ms()))?))?;
        Ok(out)
    })
    .await
}

pub fn apply_settings(ctx: &Ctx, l: Launcher, root: &Path, g: &GlobalSettings) -> Result<()> {
    let before = ctx.settings.get().game.clone();
    let after = ctx
        .settings
        .update(|s| {
            if let Some(max_mb) = g.max_mb.filter(|m| *m >= 256) {
                s.game.memory = MemoryChoice::Fixed { min_mb: g.min_mb.unwrap_or(512).min(max_mb), max_mb };
            }
            if let (Some(w), Some(h)) = (g.width, g.height) {
                (s.game.width, s.game.height) = (w, h);
            }
            s.game.fullscreen = g.fullscreen.unwrap_or(s.game.fullscreen);
            if !g.jvm_args.is_empty() {
                s.game.jvm_args = g.jvm_args.clone();
            }
        })?
        .game
        .clone();
    if after != before {
        insert(ctx, l, root, &[], Some(&SettingsChange { before, after }))?;
        ctx.events.emit(Event::SettingsChanged);
    }
    Ok(())
}
