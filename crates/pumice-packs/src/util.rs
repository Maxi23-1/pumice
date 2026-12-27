//! Small helpers shared by packs, sharing and importers.

use pumice_base::content::{ContentKind, DISABLED};
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use std::sync::atomic::{AtomicU64, Ordering};

/// A folder under the launcher's scratch space that disappears with the value.
pub struct TmpDir(PathBuf);

impl TmpDir {
    pub fn new(ctx: &Ctx) -> Result<Self> {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = ctx.paths.tmp().join(format!("packs-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fsx::remove_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = fsx::remove_all(&self.0);
    }
}

/// Validate an untrusted path inside the game folder and write it with forward slashes.
pub fn clean_path(rel: &str) -> Result<String> {
    let base = Path::new("game");
    let joined = fsx::safe_join(base, rel)?;
    fsx::rel_str(base, &joined).ctx("The path is empty")
}

/// Folder of the content a path belongs to, when it is a file the game loads as a whole.
pub fn content_kind(path: &str) -> Option<ContentKind> {
    let (folder, rest) = path.split_once('/')?;
    let kind = match folder {
        "mods" => ContentKind::Mod,
        "resourcepacks" => ContentKind::Resourcepack,
        "shaderpacks" => ContentKind::Shaderpack,
        "datapacks" => ContentKind::Datapack,
        "plugins" => ContentKind::Plugin,
        _ => return None,
    };
    let lower = rest.to_ascii_lowercase();
    let lower = lower.strip_suffix(DISABLED).unwrap_or(&lower);
    // Deeper files are data of a mod, except in the per-version folders of old Forge.
    let deep = rest.matches('/').count();
    let fits = deep == 0 || (kind == ContentKind::Mod && deep == 1);
    (fits && [".jar", ".zip", ".litemod"].iter().any(|e| lower.ends_with(e))).then_some(kind)
}

/// Split `mods/a.jar.disabled` into its lock-file path and its state.
pub fn split_disabled(path: &str) -> (String, bool) {
    match path.strip_suffix(DISABLED) {
        Some(p) if content_kind(path).is_some() => (p.to_string(), false),
        _ => (path.to_string(), true),
    }
}

/// The file on disk behind a lock-file path, switched on or off.
pub fn on_disk(game: &Path, path: &str) -> Option<(PathBuf, bool)> {
    let on = game.join(path);
    if on.is_file() {
        return Some((on, true));
    }
    let off = game.join(format!("{path}{DISABLED}"));
    (content_kind(path).is_some() && off.is_file()).then_some((off, false))
}

/// Move a file of the scratch space into the object store without copying it.
pub fn adopt(ctx: &Ctx, file: &Path) -> Result<(String, u64)> {
    let (sha1, size) = sha1_file(file)?;
    let dest = ctx.store.path(&sha1);
    if !dest.exists() {
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        fsx::rename_retry(file, &dest)?;
    }
    Ok((sha1, size))
}

/// Loader versions are written with and without the game version around them.
pub fn loader_version(kind: LoaderKind, mc: &str, raw: &str) -> String {
    let v = raw.trim();
    let v = v.strip_prefix(mc).and_then(|s| s.strip_prefix('-')).unwrap_or(v);
    let v = v.strip_suffix(mc).and_then(|s| s.strip_suffix('-')).unwrap_or(v);
    match kind {
        // 1.7.10-10.13.4.1614-1.7.10
        LoaderKind::Forge => v.split('-').next().unwrap_or(v).to_string(),
        _ => v.to_string(),
    }
}

pub fn loader(kind: LoaderKind, mc: &str, raw: &str) -> Loader {
    Loader { kind, version: loader_version(kind, mc, raw) }
}

/// Parse `fabric-0.16.5-1.21.1`, `neoforge-21.1.200`, `1.12.2-forge-14.23.5.2860` and
/// `fabric-loader-0.16.5-1.21.1`. Returns the loader and the game version when it is in there.
pub fn parse_loader_id(id: &str, mc: Option<&str>) -> Option<(Loader, Option<String>)> {
    let lower = id.trim().to_ascii_lowercase();
    // NeoForge first: its name contains "forge".
    let (kind, name) = [
        (LoaderKind::Neoforge, "neoforge"),
        (LoaderKind::Forge, "forge"),
        (LoaderKind::Fabric, "fabric-loader"),
        (LoaderKind::Fabric, "fabric"),
        (LoaderKind::Quilt, "quilt-loader"),
        (LoaderKind::Quilt, "quilt"),
    ]
    .into_iter()
    .find(|(_, n)| lower.contains(n))?;
    let at = lower.find(name)?;
    let before = lower[..at].trim_end_matches('-');
    let after = lower[at + name.len()..].trim_start_matches('-');
    let mut game = mc.map(str::to_string).or_else(|| is_mc(before).then(|| before.to_string()));
    let mut version = after.to_string();
    if game.is_none() {
        // `<loader>-<version>-<mc>` and `<loader>-<mc>-<version>`
        if let Some((v, m)) = after.rsplit_once('-').filter(|(v, m)| is_mc(m) && !v.is_empty()) {
            (version, game) = (v.to_string(), Some(m.to_string()));
        } else if let Some((m, v)) = after.split_once('-').filter(|(m, _)| is_mc(m)) {
            (version, game) = (v.to_string(), Some(m.to_string()));
        }
    }
    let version = loader_version(kind, game.as_deref().unwrap_or("-"), &version);
    Some((Loader { kind, version }, game))
}

/// Looks like a release of the game: `1.21.1`, `26.4`.
pub fn is_mc(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    let numeric = parts.iter().all(|p| !p.is_empty() && p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit()));
    (2..=3).contains(&parts.len()) && numeric && (parts[0] == "1" || parts[0].parse::<u32>().is_ok_and(|y| y >= 26))
}

/// Delete an instance this crate made. `permanent` is for one that never became complete, or when
/// the user said so. Tests must not fill the trash of the person running them.
pub fn delete_instance(ctx: &Ctx, id: &str, permanent: bool) -> Result<()> {
    if cfg!(test) && !fsx::TRASH_REFUSES.lock().iter().any(|p| ctx.paths.root().starts_with(p)) {
        ctx.instances.get(id)?;
        fsx::remove_all(&ctx.paths.instance(id))?;
        ctx.instances.reload();
        return Ok(());
    }
    ctx.instances.delete(id, permanent)
}

/// `*` within a folder, `**` across folders, `?` for one character.
pub fn glob(pattern: &str, path: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p {
            [] => s.is_empty(),
            [b'*', b'*', rest @ ..] => {
                let rest = rest.strip_prefix(b"/").unwrap_or(rest);
                (0..=s.len()).any(|i| go(rest, &s[i..]))
            }
            [b'*', rest @ ..] => {
                let end = s.iter().position(|c| *c == b'/').unwrap_or(s.len());
                (0..=end).any(|i| go(rest, &s[i..]))
            }
            [b'?', rest @ ..] => s.first().is_some_and(|c| *c != b'/') && go(rest, &s[1..]),
            [c, rest @ ..] => s.first() == Some(c) && go(rest, &s[1..]),
        }
    }
    // A long run of stars is the only way to make this slow.
    pattern.matches('*').count() <= 12 && go(pattern.as_bytes(), path.as_bytes())
}

/// Files to act on, written as paths, folders or globs.
pub fn matches_any(patterns: &[String], path: &str) -> bool {
    patterns.iter().any(|p| {
        let p = p.trim_end_matches('/');
        p == path || path.strip_prefix(p).is_some_and(|r| r.starts_with('/')) || glob(p, path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_kinds() {
        assert_eq!(clean_path("./mods\\a.jar").unwrap(), "mods/a.jar");
        for bad in ["../a", "/a", "C:/a", "mods/../../a", "", "con", "a/NUL.txt"] {
            assert!(clean_path(bad).is_err(), "{bad}");
        }
        assert_eq!(content_kind("mods/a.jar.disabled"), Some(ContentKind::Mod));
        assert_eq!(content_kind("mods/1.7.10/a.jar"), Some(ContentKind::Mod));
        assert_eq!(content_kind("mods/data/cache/a.jar"), None);
        assert_eq!(content_kind("config/a.jar"), None);
        assert_eq!(split_disabled("mods/a.jar.disabled"), ("mods/a.jar".into(), false));
        assert_eq!(split_disabled("config/x.disabled"), ("config/x.disabled".into(), true));
    }

    #[test]
    fn loader_ids() {
        let p = |s: &str, mc: Option<&str>| {
            parse_loader_id(s, mc).map(|(l, m)| format!("{} {} {}", l.kind.as_str(), l.version, m.unwrap_or("?".into())))
        };
        assert_eq!(p("fabric-0.16.5-1.21.1", None).unwrap(), "fabric 0.16.5 1.21.1");
        assert_eq!(p("fabric-loader-0.16.5-1.21.1", None).unwrap(), "fabric 0.16.5 1.21.1");
        assert_eq!(p("quilt-loader-0.26.0-1.20.1", None).unwrap(), "quilt 0.26.0 1.20.1");
        assert_eq!(p("1.12.2-forge-14.23.5.2860", None).unwrap(), "forge 14.23.5.2860 1.12.2");
        assert_eq!(p("1.7.10-Forge10.13.4.1614-1.7.10", None).unwrap(), "forge 10.13.4.1614 1.7.10");
        assert_eq!(p("neoforge-21.1.200", None).unwrap(), "neoforge 21.1.200 ?");
        assert_eq!(p("neoforge-1.20.1-47.1.99", Some("1.20.1")).unwrap(), "neoforge 47.1.99 1.20.1");
        assert_eq!(p("forge-47.2.0", Some("1.20.1")).unwrap(), "forge 47.2.0 1.20.1");
        assert!(p("1.21.1", None).is_none());
    }

    #[test]
    fn globs() {
        assert!(glob("config/*.toml", "config/a.toml"));
        assert!(!glob("config/*.toml", "config/x/a.toml"));
        assert!(glob("config/**", "config/x/a.toml"));
        assert!(glob("**/*.json", "a/b/c.json"));
        assert!(matches_any(&["config".into()], "config/x/y"));
        assert!(!matches_any(&["conf".into()], "config/x/y"));
    }
}
