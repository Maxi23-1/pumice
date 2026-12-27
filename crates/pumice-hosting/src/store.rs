//! `server.json` files. Read when asked for: there are few, and people move folders by hand.

use crate::model::Server;
use pumice_base::prelude::*;

/// Serialises read-modify-write of records.
#[derive(Default)]
struct WriteLock(parking_lot::Mutex<()>);

pub fn dir(ctx: &App, id: &str) -> PathBuf {
    ctx.paths.servers().join(id)
}

fn file(ctx: &App, id: &str) -> PathBuf {
    dir(ctx, id).join("server.json")
}

fn not_found(id: &str) -> Error {
    Error::not_found(format!("There is no server called \"{id}\"")).key("error.hosting.notFound")
}

pub fn list(ctx: &App) -> Vec<Server> {
    let mut out: Vec<Server> = std::fs::read_dir(ctx.paths.servers())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().into_string().ok()?;
            match fsx::read_json_opt::<Server>(&e.path().join("server.json")) {
                Ok(s) => s.map(|s| Server { id, ..s }),
                Err(e) => {
                    tracing::error!("skipping a server: {e}");
                    None
                }
            }
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.last_started.unwrap_or(s.created_at)));
    out
}

pub fn get(ctx: &App, id: &str) -> Result<Server> {
    if id.is_empty() || id.contains(['/', '\\', ':']) || id.starts_with('.') {
        return Err(not_found(id));
    }
    let s: Server = fsx::read_json_opt(&file(ctx, id))?.ok_or_else(|| not_found(id))?;
    Ok(Server { id: id.to_string(), ..s })
}

/// Accept an id, or an exact name.
pub fn find(ctx: &App, id_or_name: &str) -> Result<Server> {
    if let Ok(s) = get(ctx, id_or_name) {
        return Ok(s);
    }
    let mut hits = list(ctx).into_iter().filter(|s| s.name.eq_ignore_ascii_case(id_or_name));
    match (hits.next(), hits.next()) {
        (Some(s), None) => Ok(s),
        (Some(_), Some(_)) => Err(Error::conflict(format!("Several servers are called \"{id_or_name}\"")).hint("Use the id.")),
        _ => Err(not_found(id_or_name)),
    }
}

pub fn free_id(ctx: &App, name: &str) -> String {
    let base = fsx::slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while dir(ctx, &id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

pub fn save(ctx: &App, s: &Server) -> Result<()> {
    fsx::write_json(&file(ctx, &s.id), s)?;
    ctx.events.emit(Event::HostingChanged { server: s.id.clone() });
    Ok(())
}

pub fn update(ctx: &App, id: &str, f: impl FnOnce(&mut Server)) -> Result<Server> {
    try_update(ctx, id, |s| {
        f(s);
        Ok(())
    })
}

pub fn try_update(ctx: &App, id: &str, f: impl FnOnce(&mut Server) -> Result<()>) -> Result<Server> {
    let lock = ctx.ext::<WriteLock>();
    let _guard = lock.0.lock();
    let old = get(ctx, id)?;
    let mut s = old.clone();
    f(&mut s)?;
    s.id = id.to_string();
    if s != old {
        save(ctx, &s)?;
    }
    Ok(s)
}
