//! Is this the same project on another catalogue?
//!
//! A wrong yes would offer somebody else's file under a name people trust, so a similar name is never
//! enough: the author or the source code has to be the same too.

use crate::model::*;
use pumice_base::content::ContentKind;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Same,
    /// The names agree and nothing else is known. Where the code lives would settle it.
    Unsure,
    Different,
}

const CODE_HOSTS: &[&str] = &["github.com", "gitlab.com", "codeberg.org", "bitbucket.org", "git.sr.ht"];

/// `github.com/owner/name` in lower case, for addresses that lead anywhere into a repository.
pub fn repository(url: &str) -> Option<String> {
    let u = Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.trim_start_matches("www.").to_ascii_lowercase();
    if !CODE_HOSTS.contains(&host.as_str()) {
        return None;
    }
    let mut parts = u.path_segments()?.filter(|p| !p.is_empty());
    let (owner, name) = (parts.next()?, parts.next()?);
    Some(format!("{host}/{owner}/{}", name.trim_end_matches(".git")).to_ascii_lowercase())
}

/// What is left of a title without its advertising: `Geyser | Bedrock support [1.8-26.4]` is `geyser`.
pub fn bare(title: &str) -> String {
    let mut s = title.trim();
    // Some put the tags in front.
    while let Some(close) = s.strip_prefix(['[', '(', '【']).and(s.find([']', ')', '】'])) {
        let rest = s[close..].trim_start_matches([']', ')', '】']).trim();
        if squash(rest).is_empty() {
            break;
        }
        s = rest;
    }
    // Pictures around the name.
    let s = s.trim_start_matches(|c: char| !c.is_alphanumeric());
    let mut end = s.len();
    for mark in ["[", "(", "【", "|", " - ", " – ", " — ", ": ", "»", "➤", "★", "⭐", "✅", "⚡"] {
        if let Some(at) = s.find(mark).filter(|at| *at > 1) {
            end = end.min(at);
        }
    }
    let mut words: Vec<&str> = s[..end].split_whitespace().collect();
    if let [.., f, _] = words[..]
        && f.eq_ignore_ascii_case("for")
        && words.last().is_some_and(|l| PLATFORMS.contains(&squash(l).as_str()))
    {
        words.truncate(words.len() - 2);
    }
    squash(&words.join(" "))
}

const PLATFORMS: &[&str] = &["fabric", "forge", "neoforge", "quilt", "bukkit", "spigot", "paper", "minecraft"];

pub fn compare(a: &SearchHit, b: &SearchHit) -> Match {
    let kinds = a.kind == b.kind || a.kinds.contains(&b.kind) || b.kinds.contains(&a.kind);
    if a.provider == b.provider || !kinds {
        return Match::Different;
    }
    // "Waystones (Fabric)" and "Waystones (Forge)" can be two projects of one author.
    if a.kind == ContentKind::Mod && !a.loaders.is_empty() && !b.loaders.is_empty() && !a.loaders.iter().any(|l| b.loaders.contains(l)) {
        return Match::Different;
    }
    let eq = |x: &str, y: &str| !squash(x).is_empty() && squash(x) == squash(y);
    let (slug, title) = (eq(&a.slug, &b.slug), eq(&a.title, &b.title));
    let (x, y) = (bare(&a.title), bare(&b.title));
    let near = x.chars().count() > 2 && (x == y || x == squash(&b.slug) || y == squash(&a.slug));
    if !(slug || title || near) {
        return Match::Different;
    }
    if eq(&a.author, &b.author) {
        return Match::Same;
    }
    let code = |h: &SearchHit| h.source_url.as_deref().and_then(repository);
    match (code(a), code(b)) {
        (Some(x), Some(y)) if x == y => return Match::Same,
        (Some(_), Some(_)) => return Match::Different,
        _ => {}
    }
    // One site may name the lead developer and the other a team called like the project.
    let team = [a, b].iter().any(|h| eq(&h.author, &h.title));
    let nameless = a.author.is_empty() || b.author.is_empty();
    if slug && title && (team || nameless) { Match::Same } else { Match::Unsure }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::tests::blank;

    #[test]
    fn titles_lose_their_advertising() {
        for (long, short) in [
            ("Geyser | Minecraft: Bedrock Protocol Support", "geyser"),
            ("PetBlocks [GUI|Programmable|Folia|26.4]", "petblocks"),
            ("[1.8-1.21] ⚔ Guilds", "guilds"),
            ("⭐ EssentialsX ⭐", "essentialsx"),
            ("Just Enough Items (JEI)", "justenoughitems"),
            ("WorldEdit for Bukkit", "worldedit"),
            ("Waypoints for everyone", "waypointsforeveryone"),
            ("(Lib) X", "x"),
            ("[Only tags]", "onlytags"),
            ("Mod-X", "modx"),
        ] {
            assert_eq!(bare(long), short, "{long}");
        }
    }

    #[test]
    fn repositories() {
        let r = |u| repository(u).unwrap_or_default();
        assert_eq!(r("https://github.com/CaffeineMC/Sodium.git"), "github.com/caffeinemc/sodium");
        assert_eq!(r("https://www.github.com/caffeinemc/sodium/issues?q=1"), "github.com/caffeinemc/sodium");
        assert_eq!(r("https://example.org/a/b"), "");
        assert_eq!(r("https://github.com/onlyowner"), "");
    }

    #[test]
    fn never_a_look_alike() {
        let on = |p: &str, title: &str, author: &str, code: &str| SearchHit {
            source_url: Some(code.to_string()).filter(|c| !c.is_empty()),
            ..blank(p, "1", title, author)
        };
        let m = |a: &SearchHit, b: &SearchHit| (compare(a, b), compare(b, a));
        let same = (Match::Same, Match::Same);
        let sodium = on("a", "Sodium", "CaffeineMC", "https://github.com/CaffeineMC/sodium");
        // Another author's name, the same code.
        assert_eq!(m(&sodium, &on("b", "Sodium", "jellysquid3", "https://github.com/caffeinemc/sodium/")), same);
        assert_eq!(m(&sodium, &on("b", "Sodium", "somebody", "https://github.com/somebody/sodium")).0, Match::Different);
        assert_eq!(m(&sodium, &on("b", "Sodium", "somebody", "")).0, Match::Unsure);
        assert_eq!(m(&sodium, &on("b", "Sodium Extra", "CaffeineMC", "https://github.com/CaffeineMC/sodium")).0, Match::Different);
        assert_eq!(m(&on("a", "Just Enough Items", "mezz", ""), &on("b", "Just Enough Items (JEI)", "Mezz", "")), same);
        assert_eq!(m(&sodium, &sodium).0, Match::Different, "one catalogue does not list a project twice");
        let with = |h: SearchHit, l: &str| SearchHit { loaders: vec![l.into()], ..h };
        let (f, n) = (with(on("a", "Waystones", "Blay", ""), "fabric"), with(on("b", "Waystones (Forge)", "Blay", ""), "forge"));
        assert_eq!(m(&f, &n).0, Match::Different);
    }
}
