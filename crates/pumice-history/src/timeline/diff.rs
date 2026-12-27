//! What is different between two moments, in the words of a player: mods by name and version,
//! settings by key, everything else by file.

use super::repo::Moment;
use crate::files::{FileKind, FileRef, base_path};
use crate::textdiff::{self, KeyChange, TextChange};
use pumice_base::content::{ContentKind, DISABLED};
use pumice_base::prelude::*;
use pumice_content::model::squash;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Added,
    Removed,
    Updated,
    /// Switched on.
    Enabled,
    /// Switched off.
    Disabled,
    /// The same file under another name.
    Renamed,
}

/// A mod, resource pack, shader pack or data pack that changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemChange {
    pub op: ChangeOp,
    pub kind: FileKind,
    pub name: String,
    pub version_before: Option<String>,
    pub version_after: Option<String>,
    /// File on each side, as it is called on disk.
    pub path_before: Option<String>,
    pub path_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    /// `added`, `removed` or `updated`.
    pub op: ChangeOp,
    pub kind: FileKind,
    pub path: String,
    pub size_before: Option<u64>,
    pub size_after: Option<u64>,
    /// What changed inside, for text files. Only in `timeline.diff`.
    pub text: Option<TextChange>,
}

/// Counts and a few words for the list of snapshots.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Changes {
    pub mods_added: u32,
    pub mods_removed: u32,
    pub mods_updated: u32,
    /// Switched on or off.
    pub mods_toggled: u32,
    /// Resource, shader and data packs.
    pub packs: u32,
    pub configs: u32,
    /// Changed keys of `options.txt`.
    pub options: u32,
    pub other_files: u32,
    /// Game version, loader, Java, memory and similar.
    pub setup: u32,
    /// The most telling changes, a handful at most.
    pub headline: Vec<Text>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Diff {
    pub items: Vec<ItemChange>,
    pub files: Vec<FileChange>,
    pub setup: Vec<KeyChange>,
}

struct Desc {
    name: String,
    version: String,
    /// Anything that says two files are the same mod.
    ids: Vec<String>,
}

/// One archive at the top of `mods`, `resourcepacks`, `shaderpacks` or `datapacks`.
pub fn is_item(path: &str) -> bool {
    let Some((top, file)) = path.split_once('/') else { return false };
    let f = base_path(file).to_ascii_lowercase();
    matches!(top, "mods" | "resourcepacks" | "shaderpacks" | "datapacks")
        && (!file.contains('/') || top == "mods" && f.ends_with(".jar"))
        && [".jar", ".zip", ".litemod"].iter().any(|e| f.ends_with(e))
}

/// `sodium-fabric-0.6.0+mc1.21.jar` is `sodium-fabric` and `0.6.0+mc1.21`.
fn from_name(path: &str) -> (String, String) {
    let file = base_path(path.rsplit('/').next().unwrap_or(path));
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let b = stem.as_bytes();
    let cut = (1..b.len()).find(|i| {
        let digit = |j: usize| b.get(j).is_some_and(u8::is_ascii_digit);
        matches!(b[*i], b'-' | b'_' | b' ') && (digit(i + 1) || b[i + 1..].first().is_some_and(|c| *c == b'v') && digit(i + 2))
    });
    match cut {
        Some(i) => (stem[..i].to_string(), stem[i + 1..].to_string()),
        None => (stem.to_string(), String::new()),
    }
}

fn describe(ctx: &Ctx, m: &Moment, path: &str, r: &FileRef) -> Desc {
    let base = base_path(path);
    let e = m.lock.entries.iter().find(|e| e.path == base && e.sha1.eq_ignore_ascii_case(&r.sha1));
    if let Some(e) = e.or_else(|| m.lock.entries.iter().find(|e| e.sha1.eq_ignore_ascii_case(&r.sha1))) {
        let mut ids: Vec<String> = e.origin.iter().map(|o| format!("{}:{}", o.provider, o.project_id)).collect();
        ids.extend(e.mod_ids.first().map(|i| format!("id:{i}")));
        ids.push(squash(&e.name));
        let version = if e.version.is_empty() { from_name(path).1 } else { e.version.clone() };
        return Desc { name: e.name.clone(), version, ids };
    }
    // Added by hand and not yet seen by the content crate.
    let state = ctx.ext::<pumice_content::state::State>();
    let known = state.ready(ctx).and_then(|_| state.meta(ctx, &r.sha1)).ok().flatten();
    let meta = known.or_else(|| {
        let m = Arc::new(pumice_content::modfile::inspect(&ctx.store.path(&r.sha1)).ok()?);
        let _ = state.put_metas(ctx, &[(r.sha1.clone(), m.clone())]);
        Some(m)
    });
    let loader = m.setup.loader.as_ref().map(|l| l.kind.as_str());
    let e = pumice_content::scan::entry_from(base, ContentKind::Mod, meta.as_deref(), loader);
    let (stem, number) = from_name(path);
    let named = !e.mod_ids.is_empty();
    let mut ids: Vec<String> = e.mod_ids.first().map(|i| format!("id:{i}")).into_iter().collect();
    ids.push(squash(if named { &e.name } else { &stem }));
    Desc { name: if named { e.name } else { stem }, version: if e.version.is_empty() { number } else { e.version }, ids }
}

/// Files of one side with their paths.
type Side<'a> = Vec<(&'a String, &'a FileRef)>;

pub fn diff(ctx: &Ctx, a: &Moment, b: &Moment) -> Diff {
    let mut out = Diff::default();
    let (mut gone, mut new): (Side, Side) = (vec![], vec![]);
    let paths: BTreeSet<&String> = a.files.keys().chain(b.files.keys()).collect();
    for p in paths {
        let (x, y) = (a.files.get(p), b.files.get(p));
        if x.map(|r| &r.sha1) == y.map(|r| &r.sha1) {
            continue;
        }
        if is_item(p) {
            gone.extend(x.map(|r| (p, r)));
            new.extend(y.map(|r| (p, r)));
            continue;
        }
        let op = match (x, y) {
            (None, _) => ChangeOp::Added,
            (_, None) => ChangeOp::Removed,
            _ => ChangeOp::Updated,
        };
        let (size_before, size_after) = (x.map(|r| r.size), y.map(|r| r.size));
        out.files.push(FileChange { op, kind: FileKind::of(p), path: p.clone(), size_before, size_after, text: None });
    }

    let new_desc: Vec<Desc> = new.iter().map(|(p, r)| describe(ctx, b, p, r)).collect();
    let mut taken = vec![false; new.len()];
    let text = |s: String| (!s.is_empty()).then_some(s);
    for (p, r) in gone {
        let d = describe(ctx, a, p, r);
        let same_kind = |i: &usize| !taken[*i] && FileKind::of(new[*i].0) == FileKind::of(p);
        let all = || (0..new.len()).filter(same_kind);
        let twin = all()
            .find(|i| new[*i].1.sha1 == r.sha1)
            .or_else(|| all().find(|i| new_desc[*i].ids.iter().any(|x| d.ids.contains(x))))
            .or_else(|| all().find(|i| base_path(new[*i].0) == base_path(p)));
        let kind = FileKind::of(p);
        let Some(i) = twin else {
            out.items.push(ItemChange {
                op: ChangeOp::Removed,
                kind,
                name: d.name,
                version_before: text(d.version),
                version_after: None,
                path_before: Some(p.clone()),
                path_after: None,
            });
            continue;
        };
        taken[i] = true;
        let (q, s) = new[i];
        let op = match (p.ends_with(DISABLED), q.ends_with(DISABLED)) {
            _ if r.sha1 != s.sha1 => ChangeOp::Updated,
            (true, false) => ChangeOp::Enabled,
            (false, true) => ChangeOp::Disabled,
            _ => ChangeOp::Renamed,
        };
        out.items.push(ItemChange {
            op,
            kind,
            name: new_desc[i].name.clone(),
            version_before: text(d.version),
            version_after: text(new_desc[i].version.clone()),
            path_before: Some(p.clone()),
            path_after: Some(q.clone()),
        });
    }
    for (i, (p, _)) in new.iter().enumerate().filter(|(i, _)| !taken[*i]) {
        out.items.push(ItemChange {
            op: ChangeOp::Added,
            kind: FileKind::of(p),
            name: new_desc[i].name.clone(),
            version_before: None,
            version_after: text(new_desc[i].version.clone()),
            path_before: None,
            path_after: Some((*p).clone()),
        });
    }
    out.items.sort_by_key(|i| (i.kind, i.name.to_lowercase()));
    out.setup = setup_changes(a, b);
    out
}

fn setup_changes(a: &Moment, b: &Moment) -> Vec<KeyChange> {
    let flat = |m: &Moment| {
        let mut v = serde_json::to_value(&m.setup).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            let l = m.setup.loader.as_ref().map(|l| format!("{} {}", l.kind.as_str(), l.version).trim().to_string());
            o.insert("loader".into(), json!(l));
        }
        let mut out = BTreeMap::new();
        textdiff::flatten("", &v, &mut out);
        out.retain(|_, v| v != "null" && v != "{}" && v != "[]");
        out
    };
    let (x, y) = (flat(a), flat(b));
    x.keys()
        .chain(y.keys().filter(|k| !x.contains_key(*k)))
        .filter(|k| x.get(*k) != y.get(*k))
        .map(|k| KeyChange { key: k.clone(), before: x.get(k).cloned(), after: y.get(k).cloned() })
        .collect()
}

/// Read both sides of a changed file and compare them. `None` when it is not text.
pub fn text_change(ctx: &Ctx, a: &Moment, b: &Moment, path: &str, limit: usize) -> Option<TextChange> {
    let read = |m: &Moment| match m.get(path) {
        None => Some(String::new()),
        Some(r) if r.size <= textdiff::MAX_BYTES => textdiff::as_text(ctx.store.read(&r.sha1).ok()?),
        Some(_) => None,
    };
    Some(textdiff::compare(path, &read(a)?, &read(b)?, limit))
}

const HEADLINE: usize = 5;

/// Add up a difference for the list.
pub fn summary(ctx: &Ctx, a: &Moment, b: &Moment, d: &Diff) -> Changes {
    let mut c = Changes::default();
    let mut words: Vec<Text> = vec![];
    // The size and the mode of the memory setting are one thing for the player.
    let settings: BTreeSet<String> = d.setup.iter().map(|s| s.key.split('.').take(2).collect::<Vec<_>>().join(".")).collect();
    c.setup = settings.len() as u32;
    for s in &d.setup {
        let (from, to) = (s.before.clone().unwrap_or_default(), s.after.clone().unwrap_or_default());
        match s.key.as_str() {
            "mcVersion" => words.push(text!("timeline.change.minecraft", "Minecraft {from} → {to}", from = from, to = to)),
            "loader" if to.is_empty() => words.push(text!("timeline.change.loaderRemoved", "Loader {from} removed", from = from)),
            "loader" if from.is_empty() => words.push(text!("timeline.change.loaderAdded", "Loader {to} added", to = to)),
            "loader" => words.push(text!("timeline.change.loader", "{from} → {to}", from = from, to = to)),
            _ => {}
        }
    }
    let other_setup = c.setup as usize - words.len();
    if other_setup > 0 {
        words.push(text!("timeline.change.setup", "{count} launch settings changed", count = other_setup));
    }
    // Updates say more than additions, and additions more than switches.
    let rank = |o: ChangeOp| match o {
        ChangeOp::Updated => 0,
        ChangeOp::Removed => 1,
        ChangeOp::Added => 2,
        _ => 3,
    };
    let mut items: Vec<&ItemChange> = d.items.iter().collect();
    items.sort_by_key(|i| (i.kind != FileKind::Mods, rank(i.op)));
    for i in items {
        match (i.kind, i.op) {
            (FileKind::Mods, ChangeOp::Added) => c.mods_added += 1,
            (FileKind::Mods, ChangeOp::Removed) => c.mods_removed += 1,
            (FileKind::Mods, ChangeOp::Updated | ChangeOp::Renamed) => c.mods_updated += 1,
            (FileKind::Mods, _) => c.mods_toggled += 1,
            _ => c.packs += 1,
        }
        let v = |v: &Option<String>| v.clone().unwrap_or_default();
        let name = i.name.clone();
        words.push(match i.op {
            ChangeOp::Added => text!("timeline.change.added", "+ {name}", name = name),
            ChangeOp::Removed => text!("timeline.change.removed", "− {name}", name = name),
            ChangeOp::Updated if i.version_before != i.version_after && i.version_after.is_some() => {
                text!("timeline.change.updated", "{name} {from} → {to}", name = name, from = v(&i.version_before), to = v(&i.version_after))
            }
            ChangeOp::Updated => text!("timeline.change.replaced", "{name} replaced", name = name),
            ChangeOp::Enabled => text!("timeline.change.enabled", "{name} on", name = name),
            ChangeOp::Disabled => text!("timeline.change.disabled", "{name} off", name = name),
            ChangeOp::Renamed => text!("timeline.change.renamed", "{name} renamed", name = name),
        });
    }
    let mut dirs: HashMap<FileKind, BTreeSet<String>> = HashMap::new();
    for f in &d.files {
        match f.kind {
            FileKind::Config => c.configs += 1,
            FileKind::Options if f.path == "options.txt" => {
                let n = text_change(ctx, a, b, &f.path, 1000).map_or(1, |t| t.keys.len().max(1));
                c.options += n as u32;
            }
            FileKind::Resourcepacks | FileKind::Shaderpacks | FileKind::Datapacks => {
                // An unpacked pack is one thing, however many files it has.
                let top: Vec<&str> = f.path.splitn(3, '/').take(2).collect();
                dirs.entry(f.kind).or_default().insert(top.join("/"));
            }
            _ => c.other_files += 1,
        }
    }
    c.packs += dirs.values().map(|d| d.len() as u32).sum::<u32>();
    if c.configs > 0 {
        words.push(text!("timeline.change.configs", "{count} configs changed", count = c.configs));
    }
    if c.options > 0 {
        words.push(text!("timeline.change.options", "{count} game options changed", count = c.options));
    }
    if words.len() > HEADLINE {
        let more = words.len() - (HEADLINE - 1);
        words.truncate(HEADLINE - 1);
        words.push(text!("timeline.change.more", "{count} more", count = more));
    }
    c.headline = words;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_files() {
        let f = |s: &str| from_name(s);
        assert_eq!(f("mods/sodium-fabric-0.6.0+mc1.21.jar"), ("sodium-fabric".into(), "0.6.0+mc1.21".into()));
        assert_eq!(f("mods/jei_v12.jar.disabled"), ("jei".into(), "v12".into()));
        assert_eq!(f("mods/OptiFine.jar"), ("OptiFine".into(), String::new()));
        assert_eq!(f("mods/a-.jar"), ("a-".into(), String::new()));
    }
}
