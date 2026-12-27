//! Cases that people found out and no metadata mentions, from `known.json`.
//!
//! The file is meant to be edited by anyone who knows a case: every case names where it is written down
//! and brings examples, which are tested here.

use super::Certainty;
use crate::model::squash;
use crate::ranges::{Dialect, normal_mc, satisfies};
use pumice_base::prelude::*;
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    about: String,
    cases: Vec<Case>,
    moved: Vec<Moved>,
    switches: Vec<Switches>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    a: Group,
    b: Group,
    /// Loaders and game versions it is about. Empty for all.
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    minecraft: Vec<String>,
    pub certainty: Certainty,
    why: String,
    /// The one to do without: `a` or `b`. Left out when it is a matter of taste.
    #[serde(default)]
    drop: Option<Which>,
    pub source: String,
    /// Pairs written as `id version`, which the case is and is not about.
    #[cfg_attr(not(test), allow(dead_code))]
    hits: Vec<(String, String)>,
    #[cfg_attr(not(test), allow(dead_code))]
    misses: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Which {
    A,
    B,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    ids: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
}

impl Group {
    fn has(&self, id: &str, version: &str) -> bool {
        // A version that cannot be read is no reason to warn when the case is about certain ones.
        self.ids.iter().any(|i| *i == squash(id)) && satisfies(Dialect::Fabric, version, &self.versions) == Some(true)
    }
}

impl Case {
    /// `scripts/collect-texts.mjs` takes these from the file.
    pub fn why(&self) -> Text {
        Text::new(&format!("compat.known.{}", self.id), &self.why, vec![])
    }
}

/// Packages by which other mods know a mod, also the ones it has left behind.
#[derive(Debug, Deserialize)]
struct Moved {
    from: String,
    r#mod: String,
}

/// A mod whose parts can be switched off one by one in a file of the form `mixin.part=false`.
#[derive(Debug, Deserialize)]
struct Switches {
    r#mod: String,
    file: String,
    packages: Vec<String>,
}

fn file() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| serde_json::from_str(include_str!("known.json")).expect("known.json is tested"))
}

pub struct Match<'a> {
    pub case: &'static Case,
    /// The one to do without comes first, when there is one.
    pub a: &'a str,
    pub b: &'a str,
    pub drop_first: bool,
}

/// The cases about two of these mods, given as id and version.
pub fn matching<'a>(mods: &[(&'a str, &'a str)], loader: Option<&str>, mc: &str) -> Vec<Match<'a>> {
    let mc = normal_mc(mc);
    let mut out = vec![];
    for case in &file().cases {
        if !case.loaders.is_empty() && !loader.is_some_and(|l| case.loaders.iter().any(|x| x == l)) {
            continue;
        }
        if satisfies(Dialect::Fabric, &mc, &case.minecraft) == Some(false) {
            continue;
        }
        let of = |g: &'static Group| mods.iter().find(move |(id, v)| g.has(id, v)).map(|(id, _)| *id);
        let (Some(a), Some(b)) = (of(&case.a), of(&case.b)) else { continue };
        let (a, b) = if case.drop == Some(Which::B) { (b, a) } else { (a, b) };
        out.push(Match { case, a, b, drop_first: case.drop.is_some() });
    }
    out
}

/// The cases that a project of this name and one of these ids make, without looking at versions.
pub fn between(slug: &str, ids: &[String]) -> Option<&'static Case> {
    let (slug, ids) = (squash(slug), ids.iter().map(|i| squash(i)).collect::<Vec<_>>());
    file().cases.iter().filter(|c| c.certainty == Certainty::WillCrash && c.a.versions.is_empty() && c.b.versions.is_empty()).find(|c| {
        let one = |x: &Group, y: &Group| x.ids.contains(&slug) && y.ids.iter().any(|i| ids.contains(i));
        one(&c.a, &c.b) || one(&c.b, &c.a)
    })
}

/// The mod that classes of this name belong to.
pub fn mod_of(class: &str) -> Option<&'static str> {
    file().moved.iter().find(|m| class.starts_with(m.from.as_str())).map(|m| m.r#mod.as_str())
}

/// The setting that switches off the part of a mod to which a mixin belongs: file and name.
pub fn switch(id: &str, mixin: &str) -> Option<(&'static str, String)> {
    let s = file().switches.iter().find(|s| s.r#mod == id)?;
    let rest = s.packages.iter().find_map(|p| mixin.strip_prefix(p.as_str()))?;
    // The class itself has no setting, only the package it is in.
    let (part, _) = rest.rsplit_once('/')?;
    Some((&s.file, format!("mixin.{}", part.replace('/', "."))))
}

/// The files that [`switch`] can name.
pub fn switch_files() -> impl Iterator<Item = &'static str> {
    file().switches.iter().map(|s| s.file.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_case_does_what_it_says() {
        let mut ids: Vec<&str> = file().cases.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), file().cases.len(), "ids are used once");
        for c in &file().cases {
            assert!(c.source.starts_with("https://"), "{}", c.id);
            assert!(c.why.ends_with('.') && !c.hits.is_empty() && !c.misses.is_empty(), "{}", c.id);
            for g in [&c.a, &c.b] {
                assert!(g.ids.iter().all(|i| *i == squash(i)), "{}: ids are written without punctuation", c.id);
            }
            let found = |(x, y): &(String, String)| {
                let split = |s: &'static str| s.split_once(' ').unwrap_or((s, "1"));
                // Leaked in a test only.
                let (x, y): (&'static str, &'static str) = (x.clone().leak(), y.clone().leak());
                matching(&[split(x), split(y)], c.loaders.first().map(String::as_str), "1.20.1").iter().any(|m| m.case.id == c.id)
            };
            c.hits.iter().for_each(|p| assert!(found(p), "{}: {p:?}", c.id));
            c.misses.iter().for_each(|p| assert!(!found(p), "{}: {p:?}", c.id));
        }
    }

    #[test]
    fn order_and_settings() {
        let m = matching(&[("lithium", "1"), ("canary", "1")], Some("forge"), "1.20.1");
        assert_eq!((m[0].a, m[0].b, m[0].drop_first), ("canary", "lithium", true));
        assert!(between("Sodium", &["embeddium".into()]).is_some());
        assert!(between("sodium", &["iris".into()]).is_none());
        assert_eq!(mod_of("me/jellysquid/mods/sodium/client/SodiumClientMod"), Some("sodium"));
        let s = switch("lithium", "net/caffeinemc/mods/lithium/mixin/ai/pathing/PathMixin");
        assert_eq!(s, Some(("config/lithium.properties", "mixin.ai.pathing".into())));
        assert_eq!(switch("lithium", "other/PathMixin"), None);
    }
}
