//! The three-way merge between the old pack, the new pack and what the player did.
//!
//! Pure: it looks at three maps and returns a list of steps, so every case can be tested.

use pumice_base::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A file as a version of the pack has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseFile {
    pub sha1: String,
    pub size: u64,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// A mod, pack or shader rather than a setting.
    #[serde(default)]
    pub content: bool,
    /// `modrinth:<project>`, `mod:<id>` and, weaker, `file:<name without version>`.
    #[serde(default)]
    pub keys: Vec<String>,
}

fn yes() -> bool {
    true
}

/// A file as it is on disk now.
#[derive(Debug, Clone, PartialEq)]
pub struct Local {
    pub sha1: String,
    pub enabled: bool,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// Keep the file as the player has it.
    Mine,
    /// Take what the pack says.
    Pack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// You and the pack changed the same file.
    BothChanged,
    /// The pack dropped a file you had changed.
    RemovedButChanged,
    /// The pack changed a file you had deleted.
    DeletedByYou,
    /// You switched this mod to another version, and the pack now has a new one too.
    ReplacedByYou,
    /// The pack adds something you had already added yourself.
    AlreadyThere,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    /// Path to use in `keep` to decide differently.
    pub path: String,
    pub kind: ConflictKind,
    /// What was done, or will be.
    pub kept: Keep,
    /// The player's file, when it has another name.
    pub mine: Option<String>,
    pub mine_sha1: Option<String>,
    pub pack_sha1: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Write the pack's file, and take away the file it replaces.
    Put {
        path: String,
        enabled: bool,
        replaces: Option<String>,
    },
    Remove {
        path: String,
    },
    /// Only switch on or off.
    Toggle {
        path: String,
        enabled: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    /// Name of the file it takes the place of, when that is another one.
    pub from: Option<String>,
}

/// Choices that hold for every version of the pack.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// Per-file decisions for this update.
    pub keep: HashMap<String, Keep>,
    /// Keys of projects whose version the player picks.
    pub replaced: BTreeSet<String>,
    /// Paths or keys that stay switched off.
    pub disabled: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Merged {
    pub steps: Vec<Step>,
    pub added: Vec<String>,
    pub updated: Vec<FileChange>,
    pub removed: Vec<String>,
    /// Changed by the player and not by the pack.
    pub kept: Vec<String>,
    pub conflicts: Vec<Conflict>,
}

impl Merged {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Keys that really name a project. A similar file name is good enough to follow a mod from one
/// version of a pack to the next, but not to take one of the player's own mods for another.
fn strong(k: &str) -> bool {
    !k.starts_with("file:")
}

fn share(a: &[String], b: &[String], strong_only: bool) -> bool {
    a.iter().any(|k| (!strong_only || strong(k)) && b.contains(k))
}

pub fn merge(base: &BTreeMap<String, BaseFile>, new: &BTreeMap<String, BaseFile>, disk: &BTreeMap<String, Local>, rules: &Rules) -> Merged {
    merge_on(fsx::CASE_FOLDS, base, new, disk, rules)
}

/// `map` with the spelling of `names` for every path that differs only in case.
fn respell<T: Clone, N>(map: &BTreeMap<String, T>, names: &BTreeMap<String, N>) -> BTreeMap<String, T> {
    let spelled: HashMap<String, &String> = names.keys().map(|n| (n.to_lowercase(), n)).collect();
    let mut out: BTreeMap<String, T> = map.iter().filter(|(p, _)| names.contains_key(*p)).map(|(p, v)| (p.clone(), v.clone())).collect();
    for (p, v) in map {
        let name = spelled.get(&p.to_lowercase()).map_or(p, |n| *n);
        out.entry(name.clone()).or_insert_with(|| v.clone());
    }
    out
}

/// Where `Mods/A.jar` and `mods/a.jar` are one file, a pack that only changes the case must not look
/// like one new file and one that is gone: removing the "old" one would delete the new one.
fn merge_on(
    folds: bool,
    base: &BTreeMap<String, BaseFile>,
    new: &BTreeMap<String, BaseFile>,
    disk: &BTreeMap<String, Local>,
    rules: &Rules,
) -> Merged {
    if !folds {
        return merge_exact(base, new, disk, rules);
    }
    let base = respell(base, new);
    let disk = respell(&respell(disk, &base), new);
    merge_exact(&base, new, &disk, rules)
}

fn merge_exact(
    base: &BTreeMap<String, BaseFile>,
    new: &BTreeMap<String, BaseFile>,
    disk: &BTreeMap<String, Local>,
    rules: &Rules,
) -> Merged {
    let mut out = Merged::default();
    let mut pairs: HashMap<&str, &str> = HashMap::new();
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    // A mod changes its file name with every version. Strong keys first, so that a weak match
    // never steals the right partner.
    for strong_only in [true, false] {
        for (n, nf) in new.iter().filter(|(n, f)| f.content && !base.contains_key(*n)) {
            if pairs.contains_key(n.as_str()) {
                continue;
            }
            let folder = n.split('/').next();
            let partner = base.iter().find(|(b, bf)| {
                bf.content
                    && !new.contains_key(*b)
                    && !taken.contains(b.as_str())
                    && b.split('/').next() == folder
                    && share(&bf.keys, &nf.keys, strong_only)
            });
            if let Some((b, _)) = partner {
                pairs.insert(n, b);
                taken.insert(b);
            }
        }
    }
    // Something of the player's that is the same project under a name the pack does not use.
    let own = |keys: &[String], not: &[&str]| {
        disk.iter().find(|(p, l)| {
            !not.contains(&p.as_str())
                && !new.contains_key(*p)
                && !base.get(*p).is_some_and(|b| b.sha1 == l.sha1)
                && share(&l.keys, keys, true)
        })
    };
    let decision = |paths: &[&str]| paths.iter().find_map(|p| rules.keep.get(*p).copied());

    for (n, nf) in new {
        let b_path = if base.contains_key(n) { Some(n.as_str()) } else { pairs.get(n.as_str()).copied() };
        let b = b_path.and_then(|p| base.get(p));
        let at = b_path.unwrap_or(n);
        let l = disk.get(at);
        if nf.content && nf.keys.iter().any(|k| rules.replaced.contains(k)) {
            // The player's version is installed separately and replaces whatever is there.
            continue;
        }
        let off = rules.disabled.contains(n) || nf.keys.iter().any(|k| rules.disabled.contains(k));
        let enabled = if off {
            false
        } else {
            match (b, l) {
                // The player flipped the switch, or the pack did.
                (Some(b), Some(l)) if b.enabled != l.enabled => l.enabled,
                (None, Some(l)) => l.enabled,
                _ => nf.enabled,
            }
        };
        let replaces = b_path.filter(|p| *p != n && l.is_some()).map(str::to_string);
        let put = |replaces: Option<String>| Step::Put { path: n.clone(), enabled, replaces };
        let want = decision(&[n, at]).unwrap_or(Keep::Mine);
        let conflict = |kind, mine: Option<(&String, &Local)>| Conflict {
            path: n.clone(),
            kind,
            kept: want,
            mine: mine.map(|(p, _)| p.clone()),
            mine_sha1: mine.map(|(_, l)| l.sha1.clone()),
            pack_sha1: Some(nf.sha1.clone()),
        };
        match (b, l) {
            (_, Some(l)) if l.sha1 == nf.sha1 => {
                if at != n {
                    out.steps.push(put(replaces));
                    out.updated.push(FileChange { path: n.clone(), from: Some(at.to_string()) });
                } else if l.enabled != enabled {
                    out.steps.push(Step::Toggle { path: n.clone(), enabled });
                }
            }
            (None, None) => match own(&nf.keys, &[n]).filter(|_| nf.content) {
                Some((p, u)) if u.sha1 == nf.sha1 => out.kept.push(p.clone()),
                Some((p, u)) => {
                    out.conflicts.push(conflict(ConflictKind::AlreadyThere, Some((p, u))));
                    if want == Keep::Pack {
                        out.steps.push(put(Some(p.clone())));
                        out.updated.push(FileChange { path: n.clone(), from: Some(p.clone()) });
                    }
                }
                None => {
                    out.steps.push(put(None));
                    out.added.push(n.clone());
                }
            },
            (None, Some(l)) => {
                out.conflicts.push(conflict(ConflictKind::AlreadyThere, Some((n, l))));
                if want == Keep::Pack {
                    out.steps.push(put(None));
                    out.updated.push(FileChange { path: n.clone(), from: None });
                }
            }
            (Some(b), None) => {
                let mine = own(&nf.keys, &[n, at]).or_else(|| own(&b.keys, &[n, at])).filter(|_| nf.content);
                if mine.is_some_and(|(_, u)| u.sha1 == nf.sha1) {
                    out.kept.extend(mine.map(|(p, _)| p.clone()));
                } else if b.sha1 == nf.sha1 && want == Keep::Mine {
                    // The player removed or replaced it, and the pack has nothing new to say.
                    out.kept.push(mine.map_or(n, |(p, _)| p).clone());
                } else {
                    out.conflicts
                        .push(conflict(if mine.is_some() { ConflictKind::ReplacedByYou } else { ConflictKind::DeletedByYou }, mine));
                    if want == Keep::Pack {
                        out.steps.push(put(mine.map(|(p, _)| p.clone())));
                        out.added.push(n.clone());
                    }
                }
            }
            (Some(b), Some(l)) => {
                if l.sha1 == b.sha1 {
                    out.steps.push(put(replaces.clone()));
                    out.updated.push(FileChange { path: n.clone(), from: replaces });
                } else if b.sha1 == nf.sha1 && at == n && want == Keep::Mine {
                    out.kept.push(n.clone());
                } else {
                    let mine = (at.to_string(), l.clone());
                    out.conflicts.push(conflict(ConflictKind::BothChanged, Some((&mine.0, &mine.1))));
                    if want == Keep::Pack {
                        out.steps.push(put(replaces.clone()));
                        out.updated.push(FileChange { path: n.clone(), from: replaces });
                    }
                }
            }
        }
    }

    for (p, b) in base.iter().filter(|(p, _)| !new.contains_key(*p) && !taken.contains(p.as_str())) {
        if b.keys.iter().any(|k| rules.replaced.contains(k)) {
            continue;
        }
        let mine = match disk.get(p) {
            Some(l) if l.sha1 == b.sha1 => {
                out.steps.push(Step::Remove { path: p.clone() });
                out.removed.push(p.clone());
                continue;
            }
            Some(l) => Some((p, l)),
            None if b.content => own(&b.keys, &[p]),
            None => None,
        };
        let Some((at, l)) = mine else { continue };
        let want = decision(&[p, at]).unwrap_or(Keep::Mine);
        out.conflicts.push(Conflict {
            path: p.clone(),
            kind: ConflictKind::RemovedButChanged,
            kept: want,
            mine: Some(at.clone()),
            mine_sha1: Some(l.sha1.clone()),
            pack_sha1: None,
        });
        if want == Keep::Pack {
            out.steps.push(Step::Remove { path: at.clone() });
            out.removed.push(at.clone());
        }
    }
    out
}

/// `sodium-fabric-0.5.8+mc1.20.1.jar` becomes `sodiumfabric`: what stays when a mod is updated.
pub fn name_key(path: &str) -> Option<String> {
    let file = path.rsplit('/').next()?.to_ascii_lowercase();
    let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
    let mut out = String::new();
    for word in stem.split(['-', '_', '+', ' ', '[', ']', '(', ')']) {
        let version = word.starts_with(|c: char| c.is_ascii_digit())
            || (word.starts_with(['v', 'b', 'r']) && word[1..].starts_with(|c: char| c.is_ascii_digit()))
            || word.strip_prefix("mc").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        if version || matches!(word, "fabric" | "forge" | "neoforge" | "quilt" | "mc" | "") {
            continue;
        }
        out.push_str(word);
    }
    (out.len() >= 3).then(|| format!("file:{out}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(sha: &str) -> BaseFile {
        BaseFile { sha1: sha.into(), size: 1, enabled: true, content: false, keys: vec![] }
    }
    fn jar(sha: &str, project: &str) -> BaseFile {
        BaseFile { sha1: sha.into(), size: 1, enabled: true, content: true, keys: vec![format!("modrinth:{project}")] }
    }
    fn local(sha: &str) -> Local {
        Local { sha1: sha.into(), enabled: true, keys: vec![] }
    }
    fn mine(sha: &str, project: &str) -> Local {
        Local { sha1: sha.into(), enabled: true, keys: vec![format!("modrinth:{project}")] }
    }
    fn map<T: Clone>(items: &[(&str, T)]) -> BTreeMap<String, T> {
        items.iter().map(|(p, v)| (p.to_string(), v.clone())).collect()
    }
    fn put(p: &str, from: Option<&str>) -> Step {
        Step::Put { path: p.into(), enabled: true, replaces: from.map(str::to_string) }
    }

    /// Every combination of old pack, new pack and disk for one settings file.
    #[test]
    fn matrix_for_settings() {
        use ConflictKind::*;
        let f = "config/a.toml";
        type Row<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>, Option<Step>, Option<ConflictKind>, Option<Step>);
        let write = || Some(put(f, None));
        let remove = || Some(Step::Remove { path: f.into() });
        // base, new, disk -> step, conflict, step when the player says "pack"
        let rows: Vec<Row> = vec![
            (None, Some("n"), None, write(), None, write()),
            (None, Some("n"), Some("n"), None, None, None),
            (None, Some("n"), Some("x"), None, Some(AlreadyThere), write()),
            (Some("b"), None, None, None, None, None),
            (Some("b"), None, Some("b"), remove(), None, remove()),
            (Some("b"), None, Some("x"), None, Some(RemovedButChanged), remove()),
            (Some("b"), Some("b"), None, None, None, write()),
            (Some("b"), Some("b"), Some("b"), None, None, None),
            (Some("b"), Some("b"), Some("x"), None, None, write()),
            (Some("b"), Some("n"), None, None, Some(DeletedByYou), write()),
            (Some("b"), Some("n"), Some("b"), write(), None, write()),
            (Some("b"), Some("n"), Some("n"), None, None, None),
            (Some("b"), Some("n"), Some("x"), None, Some(BothChanged), write()),
            (None, None, Some("x"), None, None, None),
        ];
        for (b, n, d, step, conflict, forced) in rows {
            let one = |v: Option<&str>| v.map(|s| map(&[(f, cfg(s))])).unwrap_or_default();
            let disk = d.map(|s| map(&[(f, local(s))])).unwrap_or_default();
            let m = merge(&one(b), &one(n), &disk, &Rules::default());
            let case = format!("base {b:?}, new {n:?}, disk {d:?}");
            assert_eq!(m.steps, step.into_iter().collect::<Vec<_>>(), "{case}");
            assert_eq!(m.conflicts.iter().map(|c| c.kind).collect::<Vec<_>>(), conflict.into_iter().collect::<Vec<_>>(), "{case}");
            assert!(m.conflicts.iter().all(|c| c.kept == Keep::Mine));
            let rules = Rules { keep: [(f.to_string(), Keep::Pack)].into(), ..Default::default() };
            assert_eq!(merge(&one(b), &one(n), &disk, &rules).steps, forced.into_iter().collect::<Vec<_>>(), "{case}, forced");
        }
    }

    #[test]
    fn a_change_of_case_is_not_a_new_file() {
        let r = Rules::default();
        let base = map(&[("mods/Sodium.jar", jar("s1", "sod")), ("config/A.toml", cfg("c1")), ("config/Gone.toml", cfg("g"))]);
        let disk = map(&[("mods/Sodium.jar", mine("s1", "sod")), ("config/a.TOML", local("c1")), ("config/gone.toml", local("g"))]);
        let new = |jar_sha: &str, cfg_sha: &str| map(&[("mods/sodium.jar", jar(jar_sha, "sod")), ("config/a.toml", cfg(cfg_sha))]);
        let gone = Step::Remove { path: "config/Gone.toml".into() };

        assert_eq!(merge_on(true, &base, &new("s1", "c1"), &disk, &r).steps, std::slice::from_ref(&gone), "the same content needs nothing");
        let m = merge_on(true, &base, &new("s2", "c2"), &disk, &r);
        assert_eq!(m.steps, [put("config/a.toml", None), put("mods/sodium.jar", None), gone]);
        assert!(m.conflicts.is_empty());
        // The player's edit is still noticed.
        let edited = map(&[("config/A.toml", local("me"))]);
        assert_eq!(merge_on(true, &base, &new("s1", "c2"), &edited, &r).conflicts[0].kind, ConflictKind::BothChanged);

        // On Linux they are two files.
        let m = merge_on(false, &base, &new("s2", "c1"), &disk, &r);
        assert!(m.steps.contains(&put("mods/sodium.jar", Some("mods/Sodium.jar"))));
    }

    #[test]
    fn mods_are_followed_across_names() {
        let base = map(&[("mods/sodium-1.jar", jar("s1", "sod"))]);
        let new = map(&[("mods/sodium-2.jar", jar("s2", "sod"))]);
        let run = |disk: &[(&str, Local)], rules: &Rules| merge(&base, &new, &map(disk), rules);
        let r = Rules::default();

        let m = run(&[("mods/sodium-1.jar", mine("s1", "sod"))], &r);
        assert_eq!(m.steps, [put("mods/sodium-2.jar", Some("mods/sodium-1.jar"))]);
        assert_eq!(m.updated[0].from.as_deref(), Some("mods/sodium-1.jar"));

        // Switched off stays off.
        let off = Local { enabled: false, ..mine("s1", "sod") };
        assert_eq!(
            run(&[("mods/sodium-1.jar", off)], &r).steps,
            [Step::Put { path: "mods/sodium-2.jar".into(), enabled: false, replaces: Some("mods/sodium-1.jar".into()) }]
        );

        // Deleted stays deleted.
        let m = run(&[], &r);
        assert_eq!((m.steps.len(), m.conflicts[0].kind), (0, ConflictKind::DeletedByYou));

        // Updated by hand stays, and nothing is installed next to it.
        let m = run(&[("mods/sodium-9.jar", mine("s9", "sod"))], &r);
        assert_eq!((m.steps.len(), m.conflicts[0].kind), (0, ConflictKind::ReplacedByYou));
        assert_eq!(m.conflicts[0].mine.as_deref(), Some("mods/sodium-9.jar"));
        let force = Rules { keep: [("mods/sodium-2.jar".to_string(), Keep::Pack)].into(), ..Default::default() };
        assert_eq!(run(&[("mods/sodium-9.jar", mine("s9", "sod"))], &force).steps, [put("mods/sodium-2.jar", Some("mods/sodium-9.jar"))]);

        // The player was ahead of the pack.
        let m = run(&[("mods/other-name.jar", mine("s2", "sod"))], &r);
        assert_eq!((m.steps.len(), m.conflicts.len()), (0, 0));
    }

    #[test]
    fn own_mods_stay_and_are_not_doubled() {
        let base = map(&[("mods/a-1.jar", jar("a1", "a"))]);
        let new = map(&[("mods/a-1.jar", jar("a1", "a")), ("mods/b-2.jar", jar("b2", "b"))]);
        let disk = map(&[("mods/a-1.jar", mine("a1", "a")), ("mods/b-1.jar", mine("b1", "b")), ("mods/mine.jar", mine("m", "m"))]);
        let m = merge(&base, &new, &disk, &Rules::default());
        assert!(m.steps.is_empty(), "{:?}", m.steps);
        assert_eq!(m.conflicts[0].kind, ConflictKind::AlreadyThere);
    }

    #[test]
    fn standing_rules() {
        let base = map(&[("mods/a-1.jar", jar("a1", "a")), ("mods/b-1.jar", jar("b1", "b"))]);
        let new = map(&[("mods/a-2.jar", jar("a2", "a")), ("mods/b-2.jar", jar("b2", "b"))]);
        let disk = map(&[("mods/a-1.jar", mine("a1", "a")), ("mods/b-1.jar", mine("b1", "b"))]);
        let rules =
            Rules { replaced: ["modrinth:a".to_string()].into(), disabled: ["modrinth:b".to_string()].into(), ..Default::default() };
        let m = merge(&base, &new, &disk, &rules);
        assert_eq!(m.steps, [Step::Put { path: "mods/b-2.jar".into(), enabled: false, replaces: Some("mods/b-1.jar".into()) }]);
        // The pack drops a mod the player pinned to a version: it stays.
        let m = merge(&base, &BTreeMap::new(), &disk, &rules);
        assert_eq!(m.removed, ["mods/b-1.jar"]);
    }

    #[test]
    fn weak_names_never_touch_own_mods() {
        assert_eq!(name_key("mods/sodium-fabric-0.5.8+mc1.20.1.jar").as_deref(), Some("file:sodium"));
        assert_eq!(name_key("mods/Xaeros_Minimap_24.2.0_Fabric_1.21.jar").as_deref(), Some("file:xaerosminimap"));
        assert_eq!(name_key("mods/1.0.jar"), None);
        let weak = |sha: &str| BaseFile { keys: vec!["file:tweaks".into()], ..jar(sha, "") };
        let base = map(&[("mods/tweaks-1.jar", weak("t1"))]);
        let new = map(&[("mods/tweaks-2.jar", weak("t2"))]);
        let old = Local { sha1: "t1".into(), enabled: true, keys: vec!["file:tweaks".into()] };
        assert_eq!(
            merge(&base, &new, &map(&[("mods/tweaks-1.jar", old.clone())]), &Rules::default()).steps,
            [put("mods/tweaks-2.jar", Some("mods/tweaks-1.jar"))]
        );
        let own = map(&[("mods/tweaks-x.jar", Local { sha1: "zz".into(), ..old })]);
        let m = merge(&BTreeMap::new(), &new, &own, &Rules::default());
        assert_eq!(m.added, ["mods/tweaks-2.jar"], "another mod with a similar name is not a duplicate");
    }
}
