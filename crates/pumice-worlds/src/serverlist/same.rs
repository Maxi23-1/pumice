//! One server under several addresses: `example.com`, `play.example.com` and an address of its own
//! can all lead to the same place. A similar name or host only makes a candidate; they are one
//! server when they lead to the same target.

use super::*;
use crate::servers::{ResolvedAddress, resolve};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::time::Instant;

const KEEP: Duration = Duration::from_secs(15 * 60);
const FRONTS: &[&str] = &["play", "mc", "hub", "join", "go", "www", "server", "java", "pvp", "proxy", "lobby"];

type Targets = HashMap<String, (Instant, Option<Arc<ResolvedAddress>>)>;
#[derive(Default)]
struct Known(Mutex<Targets>);

/// Every address a server is known by, in one spelling.
pub fn addresses(s: &ListedServer) -> Vec<String> {
    std::iter::once(&s.address).chain(&s.aliases).filter_map(|a| Address::parse(a.trim_end_matches('.')).ok()).map(|a| a.public()).collect()
}

/// `play.example.com` without its front.
fn base(address: &str) -> &str {
    match address.split_once('.') {
        Some((front, rest)) if FRONTS.contains(&front) && rest.contains('.') => rest,
        _ => address,
    }
}

fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// What two entries must share to be worth a look.
pub fn clues(s: &ListedServer) -> Vec<String> {
    let mut c: Vec<String> = addresses(s).iter().map(|a| format!("@{}", base(a))).collect();
    let name = plain(&s.name);
    if name.chars().count() > 2 {
        c.push(name);
    }
    c
}

fn one_place(a: &ResolvedAddress, b: &ResolvedAddress) -> bool {
    a.port == b.port
        && (a.host.trim_end_matches('.').eq_ignore_ascii_case(b.host.trim_end_matches('.')) || a.ips.iter().any(|i| b.ips.contains(i)))
}

/// For addresses that lead to the same server, the one that stands for all of them.
pub async fn groups(ctx: &Ctx, servers: &[&ListedServer], within: Duration) -> HashMap<String, String> {
    let mut by_clue: HashMap<String, Vec<&str>> = HashMap::new();
    for s in servers {
        for c in clues(s) {
            by_clue.entry(c).or_default().push(&s.address);
        }
    }
    let mut pairs = vec![];
    for list in by_clue.into_values() {
        let mut list: Vec<String> = list.iter().filter_map(|a| Address::parse(a).ok()).map(|a| a.public()).collect();
        list.sort();
        list.dedup();
        for (i, a) in list.iter().enumerate() {
            pairs.extend(list[i + 1..].iter().map(|b| (a.clone(), b.clone())));
        }
    }
    let ask: HashSet<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).collect();
    look_up(ctx, ask, within).await;
    let known = ctx.ext::<Known>();
    let known = known.0.lock();
    let target = |a: &str| known.get(a).and_then(|(_, t)| t.clone());
    let mut root: HashMap<String, String> = HashMap::new();
    pairs.sort();
    for (a, b) in pairs {
        if target(&a).zip(target(&b)).is_some_and(|(x, y)| one_place(&x, &y)) {
            let to = root.get(&a).unwrap_or(&a).clone();
            let from = root.get(&b).unwrap_or(&b).clone();
            root.values_mut().filter(|r| **r == from).for_each(|r| r.clone_from(&to));
            root.insert(a, to.clone());
            root.insert(b, to);
        }
    }
    root
}

/// Slow answers are not waited for, but they are there the next time.
async fn look_up(ctx: &Ctx, addresses: HashSet<&String>, within: Duration) {
    let known = ctx.ext::<Known>();
    let missing: Vec<String> = {
        let mut map = known.0.lock();
        map.retain(|_, (at, _)| at.elapsed() < KEEP);
        addresses.into_iter().filter(|a| !map.contains_key(*a)).cloned().collect()
    };
    let work = missing.into_iter().map(|a| {
        let known = known.clone();
        tokio::spawn(async move {
            let target = resolve(&a).await.ok().map(Arc::new);
            known.0.lock().insert(a, (Instant::now(), target));
        })
    });
    let work: Vec<_> = work.collect();
    let _ = tokio::time::timeout(within, futures_util::future::join_all(work)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates() {
        let s = |name: &str, address: &str| ListedServer { name: name.into(), address: address.into(), ..Default::default() };
        let share = |a: &ListedServer, b: &ListedServer| clues(a).iter().any(|c| clues(b).contains(c));
        assert!(share(&s("A server", "Play.Example.com."), &s("Another", "example.com:25565")));
        assert!(share(&s("Hypixel Network!", "a.net"), &s("hypixel network", "b.org")));
        assert!(!share(&s("One", "one.minehut.gg"), &s("Two", "two.minehut.gg")), "neighbours at a host");
        assert!(!share(&s("One", "play.example.com:25570"), &s("Two", "example.com")));
        assert_eq!(base("play.com"), "play.com");
    }

    #[test]
    fn targets() {
        let t = |host: &str, port, ips: &[&str]| ResolvedAddress {
            host: host.into(),
            port,
            srv: false,
            ips: ips.iter().map(|i| i.to_string()).collect(),
        };
        assert!(one_place(&t("a.b", 1, &["1.1.1.1", "2.2.2.2"]), &t("c.d", 1, &["2.2.2.2"])));
        assert!(!one_place(&t("a.b", 1, &["1.1.1.1"]), &t("c.d", 2, &["1.1.1.1"])));
        assert!(one_place(&t("a.b.", 1, &[]), &t("A.b", 1, &[])));
    }
}
