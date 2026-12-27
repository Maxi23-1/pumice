//! The Modrinth App keeps its instances in SQLite, with two schemas.
//!
//! Only the tables named in this file are read. The same database holds logins; those tables are
//! never touched, and the copy it is read from is deleted right after.

use super::{Found, GlobalSettings, Icon};
use crate::privacy;
use crate::util::TmpDir;
use pumice_base::instance::{Loader, LoaderKind, PackLink};
use pumice_base::prelude::*;
use pumice_base::rusqlite::{Connection, OptionalExtension, Row};

/// Open a copy of a database that another program may be writing to, with its log: without the
/// log, recent changes would be missing.
pub fn open_copy<T>(ctx: &Ctx, db: &Path, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let tmp = TmpDir::new(ctx)?;
    let copy = tmp.path().join("copy.db");
    std::fs::copy(db, &copy).with_ctx(|| format!("Reading {}", db.display()))?;
    let log = |ext: &str| PathBuf::from(format!("{}{ext}", db.display()));
    if log("-wal").is_file() {
        std::fs::copy(log("-wal"), tmp.path().join("copy.db-wal")).ctx("Reading the database log")?;
    }
    let conn = Connection::open(&copy)?;
    let out = f(&conn).map_err(|e| e.hint("Close the other launcher and try again."));
    drop(conn);
    out
}

fn has_table(c: &Connection, name: &str) -> Result<bool> {
    Ok(c.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |_| Ok(())).optional()?.is_some())
}

const NEW: &str = "SELECT i.path, i.name, i.icon_path, i.created, i.last_played,
       i.submitted_time_played + i.recent_time_played, cs.game_version, cs.loader, cs.loader_version,
       l.modrinth_project_id, l.modrinth_version_id, json(o.overrides),
       (SELECT g.name FROM instance_group_memberships m JOIN instance_groups g ON g.id = m.group_id
         WHERE m.instance_id = i.id ORDER BY g.name LIMIT 1)
FROM instances i
LEFT JOIN instance_content_sets cs ON cs.id = i.applied_content_set_id
LEFT JOIN instance_links l ON l.instance_id = i.id
LEFT JOIN instance_launch_overrides o ON o.instance_id = i.id
WHERE i.install_stage = 'installed'";

const OLD: &str = "SELECT path, name, icon_path, created, last_played,
       submitted_time_played + recent_time_played, game_version, mod_loader, mod_loader_version,
       linked_project_id, linked_version_id,
       json_object('java_path', override_java_path, 'extra_launch_args', json(override_extra_launch_args),
                   'memory', override_mc_memory_max,
                   'width', override_mc_game_resolution_x, 'height', override_mc_game_resolution_y,
                   'hooks', json_object('pre_launch', override_hook_pre_launch, 'wrapper', override_hook_wrapper, 'post_exit', override_hook_post_exit)),
       json_extract(groups, '$[0]')
FROM profiles WHERE install_stage = 'installed'";

pub fn list(ctx: &Ctx, root: &Path) -> Result<Vec<Found>> {
    open_copy(ctx, &root.join("app.db"), |c| {
        let profiles = profiles_dir(c, root)?;
        let new = has_table(c, "instances")?;
        if !new && !has_table(c, "profiles")? {
            return Err(Error::unsupported("This version of the Modrinth App stores its instances in a way this launcher does not know"));
        }
        let mut stmt = c.prepare(if new { NEW } else { OLD })?;
        let mut rows = stmt.query([])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            match read(r, &profiles) {
                Ok(f) => out.push(f),
                Err(e) => tracing::warn!("skipping an instance: {e}"),
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    })
}

fn profiles_dir(c: &Connection, root: &Path) -> Result<PathBuf> {
    let custom: Option<String> =
        c.query_row("SELECT custom_dir FROM settings LIMIT 1", [], |r| r.get(0)).optional().ok().flatten().flatten();
    Ok(custom.filter(|d| !d.is_empty()).map_or_else(|| root.to_path_buf(), PathBuf::from).join("profiles"))
}

fn read(r: &Row, profiles: &Path) -> Result<Found> {
    let path: String = r.get(0)?;
    let mut f = Found::new(path.clone(), r.get::<_, String>(1)?, fsx::safe_join(profiles, &path)?);
    f.icon = r.get::<_, Option<String>>(2)?.map(|p| Icon::File(p.into()));
    f.created = r.get::<_, Option<i64>>(3)?.map(|s| s * 1000);
    f.last_played = r.get::<_, Option<i64>>(4)?.map(|s| s * 1000);
    f.play_secs = r.get::<_, Option<i64>>(5)?.unwrap_or(0).max(0) as u64;
    f.mc_version = r.get::<_, Option<String>>(6)?.unwrap_or_default();
    let loader: Option<String> = r.get(7)?;
    f.loader = loader.and_then(|l| LoaderKind::parse(&l)).map(|kind| {
        let raw = r.get::<_, Option<String>>(8).ok().flatten().unwrap_or_default();
        Loader { kind, version: crate::util::loader_version(kind, &f.mc_version, &raw) }
    });
    if let Some(project) = r.get::<_, Option<String>>(9)?.filter(|p| !p.is_empty()) {
        f.pack = Some(PackLink {
            provider: "modrinth".into(),
            project_id: Some(project),
            version_id: r.get(10)?,
            name: f.name.clone(),
            version: None,
            follow_url: None,
        });
    }
    if let Some(o) = r.get::<_, Option<String>>(11)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        overrides(&mut f, &o);
    }
    f.group = r.get::<_, Option<String>>(12)?.filter(|g| !g.is_empty());
    Ok(f)
}

fn overrides(f: &mut Found, o: &Value) {
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    // A plain number in the old schema, an object in the new one.
    let max = number(&o["memory"]).or_else(|| number(&o["memory"]["maximum"])).or_else(|| number(&o["memory"]["max"]));
    f.setup.memory = max.map(|m| (512.min(m), m));
    let size = &o["game_resolution"];
    f.setup.width = number(&o["width"]).or_else(|| number(&size[0])).or_else(|| number(&size["width"]));
    f.setup.height = number(&o["height"]).or_else(|| number(&size[1])).or_else(|| number(&size["height"]));
    f.java = o["java_path"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from);
    if let Some(a) = o["extra_launch_args"].as_array() {
        f.jvm_args(a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
    }
    let hook = |n: &str| o["hooks"][n].as_str().is_some_and(|s| !s.is_empty());
    f.commands(&[("pre_launch", hook("pre_launch")), ("wrapper", hook("wrapper")), ("post_exit", hook("post_exit"))]);
}

pub fn settings(ctx: &Ctx, root: &Path) -> Result<GlobalSettings> {
    open_copy(ctx, &root.join("app.db"), |c| {
        let row = c.query_row(
            "SELECT mc_memory_max, mc_game_resolution_x, mc_game_resolution_y, mc_force_fullscreen, json(extra_launch_args),
                    hook_pre_launch, hook_wrapper, hook_post_exit FROM settings LIMIT 1",
            [],
            |r| {
                let text = |i| r.get::<_, Option<String>>(i);
                Ok((
                    r.get::<_, Option<u32>>(0)?,
                    r.get::<_, Option<u32>>(1)?,
                    r.get::<_, Option<u32>>(2)?,
                    r.get::<_, Option<bool>>(3)?,
                    text(4)?,
                    [text(5)?, text(6)?, text(7)?],
                ))
            },
        )?;
        let args: Vec<String> = row.4.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let (kept, mut left_out) = privacy::safe_jvm_args(args);
        let (_, jvm_args) = privacy::split_memory(kept);
        left_out.extend(
            row.5
                .iter()
                .zip(["pre_launch", "wrapper", "post_exit"])
                .filter(|(v, _)| v.as_ref().is_some_and(|v| !v.is_empty()))
                .map(|(_, n)| n.to_string()),
        );
        Ok(GlobalSettings {
            min_mb: None,
            max_mb: row.0,
            width: row.1,
            height: row.2,
            fullscreen: row.3,
            jvm_args,
            left_out,
            applied: false,
        })
    })
}
