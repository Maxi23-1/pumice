//! `screenshots.*`: one gallery for all instances.
//!
//! Files stay in each instance's `screenshots` folder. The database only holds what the files
//! cannot: tags, favourites, and where a picture was taken.

use pumice_base::assets::{Asset, AssetRequest, mime_of};
use pumice_base::chrono::{Local, NaiveDateTime, TimeZone};
use pumice_base::prelude::*;
use pumice_base::rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value as Sql};
use std::collections::{HashMap, HashSet};
use tokio::sync::Semaphore;

const MIGRATIONS: &[&str] = &["
CREATE TABLE screenshots (
  instance TEXT NOT NULL, file TEXT NOT NULL, mtime INTEGER NOT NULL, size INTEGER NOT NULL,
  width INTEGER NOT NULL, height INTEGER NOT NULL, taken_at INTEGER NOT NULL, month TEXT NOT NULL,
  world TEXT, server TEXT, placed INTEGER NOT NULL DEFAULT 0, favorite INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (instance, file));
CREATE INDEX screenshots_by_time ON screenshots(taken_at);
CREATE TABLE screenshot_tags (
  instance TEXT NOT NULL, file TEXT NOT NULL, tag TEXT NOT NULL COLLATE NOCASE,
  PRIMARY KEY (instance, file, tag),
  FOREIGN KEY (instance, file) REFERENCES screenshots(instance, file) ON DELETE CASCADE);
CREATE INDEX screenshot_tags_by_tag ON screenshot_tags(tag);
"];

/// Widths thumbnails are made in. Requests round up, so that the cache stays small.
const WIDTHS: [u32; 5] = [160, 320, 640, 1280, 1920];

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ScreenshotRef {
    pub instance: String,
    /// File name inside `screenshots`.
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub instance: String,
    pub file: String,
    pub taken_at: i64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// World it was taken in, when a recorded session tells.
    pub world: Option<String>,
    /// Server it was taken on, when a recorded session tells.
    pub server: Option<String>,
    pub favorite: bool,
    pub tags: Vec<String>,
    /// Asset address of the original. Add `&w=320` for a thumbnail.
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotGrouping {
    /// Keys look like `2026-12`.
    Month,
    Instance,
    World,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotSort {
    #[default]
    Newest,
    Oldest,
    Largest,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenshotQuery {
    pub instance: Option<String>,
    pub world: Option<String>,
    pub server: Option<String>,
    /// All of these.
    pub tags: Vec<String>,
    pub favorite: Option<bool>,
    /// Looked for in the file name, tags, world and server.
    pub text: String,
    /// Taken at or after.
    pub from: Option<i64>,
    /// Taken before.
    pub to: Option<i64>,
    pub sort: ScreenshotSort,
    /// Sort by group first, and count each group over all pages.
    pub group_by: Option<ScreenshotGrouping>,
    pub offset: u32,
    /// Defaults to 200, at most 1000.
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ScreenshotPage {
    pub total: u64,
    pub items: Vec<Screenshot>,
    /// Groups in the order of the items. Empty unless `groupBy` was given.
    pub groups: Vec<ScreenshotGroup>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScreenshotGroup {
    /// Month, instance id, world or server. Null for screenshots whose place is unknown.
    pub key: Option<String>,
    pub count: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScreenshotTagParams {
    pub items: Vec<ScreenshotRef>,
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScreenshotFavoriteParams {
    pub items: Vec<ScreenshotRef>,
    pub favorite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScreenshotDeleteParams {
    pub items: Vec<ScreenshotRef>,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScreenshotExportParams {
    pub items: Vec<ScreenshotRef>,
    /// Full path of the folder to copy to.
    pub dest: PathBuf,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ScreenshotsExported {
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScreenshotTag {
    pub tag: String,
    pub count: u64,
}

fn dir(ctx: &App, instance: &str) -> PathBuf {
    ctx.paths.game_dir(instance).join("screenshots")
}

fn is_image(name: &str) -> bool {
    matches!(mime_of(name), "image/png" | "image/jpeg" | "image/webp")
}

/// Path of a screenshot, refusing anything that is not a picture directly inside the folder.
fn locate(ctx: &App, r: &ScreenshotRef) -> Result<PathBuf> {
    if r.file.contains(['/', '\\']) || !is_image(&r.file) {
        return Err(Error::invalid(format!("\"{}\" is not a screenshot", r.file)));
    }
    fsx::safe_join(&dir(ctx, &ctx.instances.get(&r.instance)?.id), &r.file)
}

/// `2026-12-27_10.11.12.png` holds the local time; other names fall back to the file's date.
fn taken_at(file: &str, mtime: i64) -> i64 {
    file.get(..19)
        .and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%d_%H.%M.%S").ok())
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map_or(mtime, |t| t.timestamp_millis())
}

fn month(at: i64) -> String {
    Local.timestamp_millis_opt(at).single().map(|t| t.format("%Y-%m").to_string()).unwrap_or_default()
}

/// Bring the index up to date. Only looks inside files that are new or changed.
fn sync(ctx: &App) -> Result<()> {
    ctx.db.migrate("screenshots", MIGRATIONS)?;
    let mut known: HashMap<(String, String), (i64, u64)> = ctx.db.with(|c| {
        let mut q = c.prepare_cached("SELECT instance, file, mtime, size FROM screenshots")?;
        let rows = q.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get::<_, i64>(3)? as u64))))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    })?;
    struct New {
        instance: String,
        file: String,
        mtime: i64,
        size: u64,
        dims: (u32, u32),
    }
    let mut new = vec![];
    for inst in ctx.instances.list() {
        for e in std::fs::read_dir(dir(ctx, &inst.id)).into_iter().flatten().flatten() {
            let Ok(file) = e.file_name().into_string() else { continue };
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() || !is_image(&file) {
                continue;
            }
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
            let key = (inst.id.clone(), file);
            if known.remove(&key) == Some((mtime, meta.len())) {
                continue;
            }
            // A picture the game is still writing has no readable size yet; the next change fixes it.
            let dims = image::image_dimensions(e.path()).unwrap_or((0, 0));
            new.push(New { instance: key.0, file: key.1, mtime, size: meta.len(), dims });
        }
    }
    let gone: Vec<_> = known.into_keys().collect();
    ctx.db.with(|c| {
        let tx = c.transaction()?;
        for (instance, file) in &gone {
            // Changed files are in both lists: they keep their row, and with it their tags.
            if !new.iter().any(|n| n.instance == *instance && n.file == *file) {
                tx.execute("DELETE FROM screenshots WHERE instance = ?1 AND file = ?2", [instance, file])?;
            }
        }
        for n in &new {
            let at = taken_at(&n.file, n.mtime);
            tx.execute(
                "INSERT INTO screenshots(instance, file, mtime, size, width, height, taken_at, month) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT(instance, file) DO UPDATE SET mtime = excluded.mtime, size = excluded.size,
                   width = excluded.width, height = excluded.height",
                params![n.instance, n.file, n.mtime, n.size as i64, n.dims.0, n.dims.1, at, month(at)],
            )?;
        }
        place(&tx)?;
        tx.commit()?;
        Ok(())
    })
}

/// Fill in world and server from the sessions recorded by the statistics module. Its tables may
/// not exist, or may look different one day: then the place stays unknown.
fn place(c: &Connection) -> Result<()> {
    let has = |table: &str, columns: &[&str]| -> Result<bool> {
        let mut q = c.prepare_cached("SELECT name FROM pragma_table_info(?1)")?;
        let found: HashSet<String> = q.query_map([table], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        Ok(columns.iter().all(|c| found.contains(*c)))
    };
    if !has("insight_sessions", &["session", "instance"])?
        || !has("insight_visits", &["session", "kind", "name", "started_at", "ended_at"])?
    {
        return Ok(());
    }
    let mut todo = c.prepare_cached("SELECT rowid, instance, taken_at FROM screenshots WHERE placed = 0")?;
    let rows: Vec<(i64, String, i64)> =
        todo.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
    // File names only have whole seconds, hence the tolerance at the start.
    let mut find = c.prepare_cached(
        "SELECT v.kind, v.name FROM insight_visits v JOIN insight_sessions s ON s.session = v.session
         WHERE s.instance = ?1 AND v.name <> '' AND v.started_at <= ?2 + 999 AND COALESCE(v.ended_at, ?3) >= ?2
         ORDER BY v.started_at DESC LIMIT 1",
    )?;
    let now = now_ms();
    for (id, instance, at) in rows {
        let hit: Option<(String, String)> = find.query_row(params![instance, at, now], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let (world, server) = match &hit {
            Some((k, n)) if k == "world" => (Some(n), None),
            Some((k, n)) if k == "server" => (None, Some(n)),
            _ => (None, None),
        };
        // Give the session a day to be written before giving up.
        if hit.is_some() || at < now - 86_400_000 {
            c.execute("UPDATE screenshots SET world = ?2, server = ?3, placed = 1 WHERE rowid = ?1", params![id, world, server])?;
        }
    }
    Ok(())
}

pub fn list(ctx: &App, q: &ScreenshotQuery) -> Result<ScreenshotPage> {
    sync(ctx)?;
    let mut clauses: Vec<String> = vec!["1".into()];
    let mut args: Vec<Sql> = vec![];
    let mut add = |sql: &str, v: Sql| {
        args.push(v);
        clauses.push(sql.replace('?', &format!("?{}", args.len())));
    };
    if let Some(i) = &q.instance {
        add("instance = ?", ctx.instances.find(i)?.id.clone().into());
    }
    if let Some(w) = &q.world {
        add("world = ?", w.clone().into());
    }
    if let Some(s) = &q.server {
        add("server = ?", s.clone().into());
    }
    if let Some(f) = q.favorite {
        add("favorite = ?", i64::from(f).into());
    }
    if let Some(t) = q.from {
        add("taken_at >= ?", t.into());
    }
    if let Some(t) = q.to {
        add("taken_at < ?", t.into());
    }
    const TAGS: &str = "SELECT 1 FROM screenshot_tags t WHERE t.instance = s.instance AND t.file = s.file";
    for t in &q.tags {
        add(&format!("EXISTS ({TAGS} AND t.tag = ?)"), t.trim().to_string().into());
    }
    if !q.text.trim().is_empty() {
        let escaped = q.text.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        add(
            &format!(
                "(file LIKE ? ESCAPE '\\' OR world LIKE ? ESCAPE '\\' OR server LIKE ? ESCAPE '\\'
                  OR EXISTS ({TAGS} AND t.tag LIKE ? ESCAPE '\\'))"
            ),
            format!("%{escaped}%").into(),
        );
    }
    let filter = clauses.join(" AND ");
    let order = match q.sort {
        ScreenshotSort::Newest => "taken_at DESC, file DESC",
        ScreenshotSort::Oldest => "taken_at, file",
        ScreenshotSort::Largest => "size DESC, file",
    };
    let column = q.group_by.map(|g| match g {
        ScreenshotGrouping::Month => "month",
        ScreenshotGrouping::Instance => "instance",
        ScreenshotGrouping::World => "world",
        ScreenshotGrouping::Server => "server",
    });
    // Months run in the direction of time, the other groups by name with "unknown" at the end.
    let grouped = column.map(|c| match (q.group_by, q.sort) {
        (Some(ScreenshotGrouping::Month), ScreenshotSort::Oldest) => c.to_string(),
        (Some(ScreenshotGrouping::Month), _) => format!("{c} DESC"),
        _ => format!("{c} IS NULL, {c} COLLATE NOCASE, {c}"),
    });
    ctx.db.with(|c| {
        let total: i64 =
            c.query_row(&format!("SELECT COUNT(*) FROM screenshots s WHERE {filter}"), params_from_iter(&args), |r| r.get(0))?;
        let groups = match (column, &grouped) {
            (Some(col), Some(by)) => c
                .prepare(&format!("SELECT {col}, COUNT(*) FROM screenshots s WHERE {filter} GROUP BY {col} ORDER BY {by}"))?
                .query_map(params_from_iter(&args), |r| Ok(ScreenshotGroup { key: r.get(0)?, count: r.get::<_, i64>(1)? as u64 }))?
                .collect::<std::result::Result<_, _>>()?,
            _ => vec![],
        };
        let by = grouped.map(|g| format!("{g}, ")).unwrap_or_default();
        let sql = format!(
            "SELECT instance, file, taken_at, size, width, height, world, server, favorite, mtime,
               (SELECT json_group_array(tag) FROM (SELECT tag FROM screenshot_tags t
                 WHERE t.instance = s.instance AND t.file = s.file ORDER BY tag))
             FROM screenshots s WHERE {filter} ORDER BY {by}{order} LIMIT {} OFFSET {}",
            q.limit.unwrap_or(200).clamp(1, 1000),
            q.offset
        );
        let items = c
            .prepare(&sql)?
            .query_map(params_from_iter(&args), |r| {
                let (instance, file): (String, String) = (r.get(0)?, r.get(1)?);
                Ok(Screenshot {
                    url: crate::asset_url("screenshot", &[&instance, &file], r.get(9)?),
                    taken_at: r.get(2)?,
                    size: r.get::<_, i64>(3)? as u64,
                    width: r.get(4)?,
                    height: r.get(5)?,
                    world: r.get(6)?,
                    server: r.get(7)?,
                    favorite: r.get(8)?,
                    tags: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
                    instance,
                    file,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(ScreenshotPage { total: total as u64, items, groups })
    })
}

fn clean_tags(tags: &[String]) -> Result<Vec<String>> {
    tags.iter()
        .map(|t| {
            let t = t.trim();
            if t.is_empty() || t.chars().count() > 60 || t.chars().any(char::is_control) {
                return Err(Error::invalid("A tag has 1 to 60 characters"));
            }
            Ok(t.to_string())
        })
        .collect()
}

pub fn tag(ctx: &App, p: &ScreenshotTagParams) -> Result<()> {
    let (add, remove) = (clean_tags(&p.add)?, clean_tags(&p.remove)?);
    sync(ctx)?;
    ctx.db.with(|c| {
        let tx = c.transaction()?;
        for i in &p.items {
            for t in &remove {
                tx.execute("DELETE FROM screenshot_tags WHERE instance = ?1 AND file = ?2 AND tag = ?3", [&i.instance, &i.file, t])?;
            }
            for t in &add {
                // Selecting from the parent skips pictures that are gone.
                tx.execute(
                    "INSERT OR IGNORE INTO screenshot_tags SELECT instance, file, ?3 FROM screenshots WHERE instance = ?1 AND file = ?2",
                    [&i.instance, &i.file, t],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    })
}

pub fn favorite(ctx: &App, items: &[ScreenshotRef], on: bool) -> Result<()> {
    sync(ctx)?;
    ctx.db.with(|c| {
        let tx = c.transaction()?;
        for i in items {
            tx.execute("UPDATE screenshots SET favorite = ?3 WHERE instance = ?1 AND file = ?2", params![i.instance, i.file, on])?;
        }
        tx.commit()?;
        Ok(())
    })
}

pub fn delete(ctx: &App, items: &[ScreenshotRef], permanent: bool) -> Result<()> {
    // Check all of them before touching any.
    let paths = items.iter().map(|i| locate(ctx, i)).collect::<Result<Vec<_>>>()?;
    let mut refused = None;
    for p in &paths {
        let thumb = thumb_key(p);
        // The others can still go; the same list can be sent again.
        if let Err(e) = fsx::dispose(p, permanent) {
            refused.get_or_insert(e);
            continue;
        }
        if let Some(key) = thumb {
            for w in WIDTHS {
                fsx::remove_all(&thumb_path(ctx, &key, w))?;
            }
        }
    }
    sync(ctx)?;
    refused.map_or(Ok(()), Err)
}

pub fn export(ctx: &App, items: &[ScreenshotRef], dest: &Path) -> Result<Vec<PathBuf>> {
    if !dest.is_absolute() {
        return Err(Error::invalid("The destination must be a full path"));
    }
    std::fs::create_dir_all(dest).with_ctx(|| format!("Creating {}", dest.display()))?;
    let mut out = vec![];
    for i in items {
        let from = locate(ctx, i)?;
        let (stem, ext) = i.file.rsplit_once('.').unwrap_or((&i.file, "png"));
        let mut to = dest.join(&i.file);
        let mut n = 2;
        while to.exists() {
            to = dest.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        fsx::copy_file(&from, &to).with_ctx(|| format!("Copying {}", i.file))?;
        out.push(to);
    }
    Ok(out)
}

pub fn tags(ctx: &App) -> Result<Vec<ScreenshotTag>> {
    sync(ctx)?;
    ctx.db.with(|c| {
        let mut q = c.prepare("SELECT tag, COUNT(*) AS n FROM screenshot_tags GROUP BY tag ORDER BY n DESC, tag")?;
        let rows = q.query_map([], |r| Ok(ScreenshotTag { tag: r.get(0)?, count: r.get::<_, i64>(1)? as u64 }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    })
}

/// Changes with the file, so a thumbnail can never be stale.
fn thumb_key(path: &Path) -> Option<String> {
    let len = path.metadata().ok()?.len();
    let id = format!("{}|{len}|{}", path.display(), fsx::mtime_ms(path)?);
    Some(crate::nbt::store::sha1(id.as_bytes()))
}

fn thumb_path(ctx: &App, key: &str, w: u32) -> PathBuf {
    ctx.paths.cache().join("thumbs").join(&key[..2]).join(format!("{key}-{w}.jpg"))
}

fn make_thumb(path: &Path, w: u32) -> Result<Vec<u8>> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let bad = |e: image::ImageError| Error::corrupt(format!("The picture cannot be read: {e}"));
    let img = reader.decode().map_err(bad)?;
    let small = if img.width() > w { img.thumbnail(w, u32::MAX) } else { img };
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&small.to_rgb8()).map_err(bad)?;
    Ok(out)
}

/// Decoding a 4K picture takes tens of megabytes, so only a few run at once.
struct Decoders(Semaphore);

impl Default for Decoders {
    fn default() -> Self {
        Self(Semaphore::new(std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4)))
    }
}

/// `/screenshot/<instance>/<file>`, and `?w=` for a JPEG thumbnail at least that wide.
pub(crate) async fn asset(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let shot = ScreenshotRef { instance: r.seg(0)?.to_string(), file: r.rest(1) };
    let path = locate(&ctx, &shot)?;
    let immutable = r.param("v").is_some();
    let Some(w) = r.param("w") else {
        let bytes = fsx::blocking(move || Ok(std::fs::read(&path)?)).await?;
        return Ok(Asset { mime: mime_of(&shot.file), bytes, immutable });
    };
    let w: u32 = w.parse().map_err(|_| Error::invalid("Bad thumbnail width"))?;
    let w = WIDTHS.into_iter().find(|x| *x >= w).unwrap_or(WIDTHS[WIDTHS.len() - 1]);
    let cached = {
        let (ctx, path) = (ctx.clone(), path.clone());
        fsx::blocking(move || {
            let key = thumb_key(&path).ok_or_else(|| Error::not_found("This screenshot no longer exists"))?;
            let file = thumb_path(&ctx, &key, w);
            Ok((std::fs::read(&file).ok(), file))
        })
        .await?
    };
    let bytes = match cached {
        (Some(b), _) => b,
        (None, file) => {
            let decoders = ctx.ext::<Decoders>();
            let _slot = decoders.0.acquire().await.map_err(|_| Error::cancelled())?;
            fsx::blocking(move || {
                // Another request may have made it while this one waited.
                if let Ok(b) = std::fs::read(&file) {
                    return Ok(b);
                }
                let b = make_thumb(&path, w)?;
                fsx::write_atomic(&file, &b)?;
                Ok(b)
            })
            .await?
        }
    };
    Ok(Asset { mime: "image/jpeg", bytes, immutable })
}

fn announce(ctx: &App) -> Ok_ {
    ctx.events.emit(Event::ScreenshotsChanged);
    Ok_::Yes
}

pub fn register(r: &mut Registry) {
    r.add(
        "screenshots.list",
        Scope::ScreenshotsRead,
        "Screenshots of all instances, filtered, sorted and grouped.",
        |ctx, q: ScreenshotQuery| fsx::blocking(move || list(&ctx, &q)),
    );
    r.add("screenshots.tag", Scope::ScreenshotsWrite, "Add tags to screenshots, or take them off.", |ctx, p: ScreenshotTagParams| {
        fsx::blocking(move || {
            tag(&ctx, &p)?;
            Ok(announce(&ctx))
        })
    });
    r.add(
        "screenshots.favorite",
        Scope::ScreenshotsWrite,
        "Mark screenshots as favourites, or unmark them.",
        |ctx, p: ScreenshotFavoriteParams| {
            fsx::blocking(move || {
                favorite(&ctx, &p.items, p.favorite)?;
                Ok(announce(&ctx))
            })
        },
    );
    r.add("screenshots.delete", Scope::ScreenshotsWrite, "Move screenshots to the trash.", |ctx, p: ScreenshotDeleteParams| {
        fsx::blocking(move || {
            delete(&ctx, &p.items, p.permanent)?;
            Ok(announce(&ctx))
        })
    })
    .destructive();
    r.add("screenshots.export", Scope::System, "Copy screenshots to a folder.", |ctx, p: ScreenshotExportParams| {
        fsx::blocking(move || Ok(ScreenshotsExported { paths: export(&ctx, &p.items, &p.dest)? }))
    });
    r.add("screenshots.tags", Scope::ScreenshotsRead, "Tags in use, the most common first.", |ctx, _: NoParams| {
        fsx::blocking(move || tags(&ctx))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::testing;

    fn shot(ctx: &App, instance: &str, file: &str) -> ScreenshotRef {
        let p = dir(ctx, instance).join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(400, 200, image::Rgb([200, 10, 10])).save(p).unwrap();
        ScreenshotRef { instance: instance.into(), file: file.into() }
    }

    #[test]
    fn index_tags_groups() {
        let (tmp, ctx, a) = testing::app();
        let b = testing::add_instance(&ctx, "Other", "1.8.9");
        let one = shot(&ctx, &a, "2026-11-02_10.00.00.png");
        let two = shot(&ctx, &a, "2026-12-02_10.00.00.png");
        let three = shot(&ctx, &b, "2026-12-03_10.00.00.png");
        std::fs::write(dir(&ctx, &a).join("notes.txt"), "x").unwrap();

        let q = ScreenshotQuery::default();
        let page = list(&ctx, &q).unwrap();
        assert_eq!((page.total, page.items[0].file.as_str()), (3, three.file.as_str()));
        assert_eq!((page.items[0].width, page.items[0].height), (400, 200));

        let items = vec![one.clone(), three.clone(), ScreenshotRef { instance: a.clone(), file: "gone.png".into() }];
        tag(&ctx, &ScreenshotTagParams { items, add: vec!["Base".into(), "50%".into()], remove: vec![] }).unwrap();
        tag(&ctx, &ScreenshotTagParams { items: vec![three.clone()], add: vec!["base".into()], remove: vec!["50%".into()] }).unwrap();
        favorite(&ctx, std::slice::from_ref(&two), true).unwrap();
        assert_eq!(tags(&ctx).unwrap()[0], ScreenshotTag { tag: "Base".into(), count: 2 });

        let count = |q: ScreenshotQuery| list(&ctx, &q).unwrap().total;
        assert_eq!(count(ScreenshotQuery { tags: vec!["BASE".into()], ..q.clone() }), 2);
        assert_eq!(count(ScreenshotQuery { text: "50%".into(), ..q.clone() }), 1);
        assert_eq!(count(ScreenshotQuery { text: "_".into(), instance: Some("Other".into()), ..q.clone() }), 1);
        assert_eq!(count(ScreenshotQuery { favorite: Some(true), ..q.clone() }), 1);
        let g = list(&ctx, &ScreenshotQuery { group_by: Some(ScreenshotGrouping::Month), ..q.clone() }).unwrap().groups;
        assert_eq!(g[0], ScreenshotGroup { key: Some("2026-12".into()), count: 2 });
        assert_eq!(g.len(), 2);

        // A changed file keeps its tags; a deleted one disappears.
        image::RgbImage::new(20, 10).save(dir(&ctx, &a).join(&one.file)).unwrap();
        let page = list(&ctx, &ScreenshotQuery { tags: vec!["base".into()], instance: Some(a.clone()), ..q.clone() }).unwrap();
        assert_eq!(page.items[0].width, 20);
        let out = tmp.path().join("out");
        export(&ctx, std::slice::from_ref(&two), &out).unwrap();
        assert!(export(&ctx, std::slice::from_ref(&two), &out).unwrap()[0].ends_with("2026-12-02_10.00.00 (2).png"));
        delete(&ctx, &[one, two], true).unwrap();
        assert_eq!(count(q), 1);
        assert!(delete(&ctx, &[ScreenshotRef { instance: a.clone(), file: "../options.png".into() }], true).is_err());
        assert!(delete(&ctx, &[ScreenshotRef { instance: a, file: "options.txt".into() }], true).is_err());
    }

    #[test]
    fn place_comes_from_recorded_sessions() {
        let (_t, ctx, id) = testing::app();
        shot(&ctx, &id, "2026-01-02_10.00.00.png");
        let at = list(&ctx, &ScreenshotQuery::default()).unwrap().items[0].taken_at;
        ctx.db
            .with(|c| {
                Ok(c.execute_batch(&format!(
                    "CREATE TABLE insight_sessions (session TEXT, instance TEXT);
                     CREATE TABLE insight_visits (session TEXT, kind TEXT, name TEXT, started_at INTEGER, ended_at INTEGER);
                     INSERT INTO insight_sessions VALUES ('s', '{id}');
                     INSERT INTO insight_visits VALUES ('s', 'world', 'Home', {}, {}), ('s', 'server', 'a.b', {}, NULL);",
                    at - 5000,
                    at + 5000,
                    at + 6000
                ))?)
            })
            .unwrap();
        let q = ScreenshotQuery { group_by: Some(ScreenshotGrouping::World), ..Default::default() };
        let page = list(&ctx, &q).unwrap();
        assert_eq!(page.items[0].world.as_deref(), Some("Home"));
        assert_eq!(page.groups[0].key.as_deref(), Some("Home"));
    }

    #[tokio::test]
    async fn thumbnails_are_cached() {
        let (_t, ctx, id) = testing::app();
        let s = shot(&ctx, &id, "a b.png");
        let get = |w: Option<&str>| {
            let query = w.map(|w| ("w".to_string(), w.to_string())).into_iter().collect();
            asset(ctx.clone(), AssetRequest { path: vec![s.instance.clone(), s.file.clone()], query })
        };
        assert_eq!(get(None).await.unwrap().mime, "image/png");
        let t = get(Some("100")).await.unwrap();
        let img = image::load_from_memory(&t.bytes).unwrap();
        assert_eq!((t.mime, img.width(), img.height()), ("image/jpeg", 160, 80));
        let files = walkdir::WalkDir::new(ctx.paths.cache().join("thumbs")).into_iter().flatten().filter(|e| e.path().is_file());
        assert_eq!(files.count(), 1);
        assert_eq!(get(Some("150")).await.unwrap().bytes, t.bytes);
        assert!(get(Some("x")).await.is_err());
        delete(&ctx, std::slice::from_ref(&s), true).unwrap();
        assert!(get(Some("100")).await.is_err());
    }
}
