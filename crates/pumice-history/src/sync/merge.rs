//! The three-way decision, piece by piece: what the group agreed on, what each instance had when
//! it was last synced, and what it has now. Pure functions on in-memory state.

use super::units::{Units, Val};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

/// What the group agrees on for one piece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// Null: it was removed on purpose.
    pub val: Option<Val>,
    pub at: i64,
    /// Instance it came from.
    pub from: String,
}

/// What an instance looked like after its last sync.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub joined: bool,
    /// Its own values at that moment.
    pub had: BTreeMap<String, String>,
    /// The group's value it was given, or that it said no to. It is not offered again until the
    /// group changes. `-` stands for removed.
    pub got: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupState {
    pub shared: BTreeMap<String, Shared>,
    pub members: BTreeMap<String, Seen>,
    pub last_sync: Option<i64>,
}

/// Both sides changed the same thing. The newer one was kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clash {
    pub unit: String,
    pub kept: Option<Val>,
    pub kept_from: String,
    pub lost: Option<Val>,
    pub lost_from: String,
}

fn mark(v: Option<&Val>) -> String {
    v.map_or_else(|| "-".to_string(), |v| v.v.clone())
}

/// Joins two versions of a text file that grew from the same base. Returns the joined file and
/// whether some lines clashed. Arguments: unit, base hash, winner, loser.
pub type Join<'a> = dyn Fn(&str, &str, &Val, &Val) -> Option<(Val, bool)> + 'a;

pub struct Rules<'a> {
    /// Whether removing something in one instance removes it everywhere.
    pub deletes: bool,
    /// Moment of the change when the disk cannot tell; the end of a run, for example.
    pub now: Option<i64>,
    pub join: &'a Join<'a>,
}

/// Take what changed in an instance into the group.
pub fn pull(st: &mut GroupState, id: &str, here: &Units, r: &Rules) -> Vec<Clash> {
    let seen = st.members.entry(id.to_string()).or_default();
    let mut clashes = vec![];
    let units: std::collections::BTreeSet<&String> = here.keys().chain(seen.had.keys()).collect();
    let mut updates: Vec<(String, Shared)> = vec![];
    for u in units {
        let o = here.get(u);
        let shared = st.shared.get(u);
        if !seen.joined {
            // The group was there first; a newcomer only adds what nobody has.
            if let (Some(o), None) = (o, shared) {
                updates.push((u.clone(), Shared { at: o.at, val: Some(o.clone()), from: id.into() }));
            }
            continue;
        }
        let had = seen.had.get(u);
        if o.map(|o| &o.v) == had {
            continue;
        }
        let got = seen.got.get(u);
        let theirs = shared.and_then(|s| s.val.as_ref());
        let group_moved = shared.is_some() && got.is_none_or(|g| *g != mark(theirs));
        let at = r.now.unwrap_or_else(|| o.map_or_else(now_ms, |o| o.at));
        let Some(o) = o else {
            if r.deletes && shared.is_some_and(|s| s.val.is_some()) && !group_moved {
                updates.push((u.clone(), Shared { val: None, at, from: id.into() }));
            }
            // Otherwise it is only gone here, and it stays gone until the group changes it.
            continue;
        };
        if theirs.is_some_and(|t| t.v == o.v) {
            continue;
        }
        let mine = Shared { val: Some(o.clone()), at, from: id.into() };
        let Some(s) = shared.filter(|_| group_moved) else {
            updates.push((u.clone(), mine));
            continue;
        };
        let i_win = at >= s.at;
        if let (Some(base), Some(t)) = (had, theirs)
            && let Some((joined, clashed)) = if i_win { (r.join)(u, base, o, t) } else { (r.join)(u, base, t, o) }
        {
            if clashed {
                clashes.push(clash(u, id, o, s, i_win));
            }
            updates.push((u.clone(), Shared { val: Some(joined), at: at.max(s.at), from: id.into() }));
            continue;
        }
        clashes.push(clash(u, id, o, s, i_win));
        if i_win {
            updates.push((u.clone(), mine));
        }
    }
    st.shared.extend(updates);
    seen.joined = true;
    for (u, v) in here {
        seen.had.insert(u.clone(), v.v.clone());
        // Where both agree, there is nothing to give.
        if st.shared.get(u).and_then(|s| s.val.as_ref()).is_some_and(|s| s.v == v.v) {
            seen.got.insert(u.clone(), v.v.clone());
        }
    }
    let gone: Vec<String> = seen.had.keys().filter(|u| !here.contains_key(*u)).cloned().collect();
    for u in gone {
        seen.had.remove(&u);
        // Declined: do not bring back what was deleted here.
        if let Some(s) = st.shared.get(&u) {
            seen.got.insert(u, mark(s.val.as_ref()));
        }
    }
    clashes
}

fn clash(u: &str, id: &str, mine: &Val, s: &Shared, i_win: bool) -> Clash {
    let (me, them) = ((Some(mine.clone()), id.to_string()), (s.val.clone(), s.from.clone()));
    let ((kept, kept_from), (lost, lost_from)) = if i_win { (me, them) } else { (them, me) };
    Clash { unit: u.into(), kept, kept_from, lost, lost_from }
}

/// What an instance still has to be given. Call it after [`pull`].
pub fn due(st: &GroupState, id: &str, here: &Units, covers: impl Fn(&str) -> bool) -> Vec<(String, Option<Val>)> {
    let empty = Seen::default();
    let seen = st.members.get(id).unwrap_or(&empty);
    st.shared
        .iter()
        .filter(|(u, _)| covers(u))
        .filter(|(u, s)| here.get(*u).map(|v| &v.v) != s.val.as_ref().map(|v| &v.v) && seen.got.get(*u) != Some(&mark(s.val.as_ref())))
        .map(|(u, s)| (u.clone(), s.val.clone()))
        .collect()
}

/// Remember what an instance was given and what it looks like now.
pub fn settle(st: &mut GroupState, id: &str, offered: &[String], here: &Units) {
    let marks: Vec<(String, String)> = offered.iter().filter_map(|u| Some((u.clone(), mark(st.shared.get(u)?.val.as_ref())))).collect();
    let seen = st.members.entry(id.to_string()).or_default();
    seen.joined = true;
    seen.got.extend(marks);
    for u in offered {
        match here.get(u) {
            Some(v) => drop(seen.had.insert(u.clone(), v.v.clone())),
            None => drop(seen.had.remove(u)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(v: &[(&str, &str, i64)]) -> Units {
        v.iter().map(|(k, v, at)| (k.to_string(), Val { v: v.to_string(), at: *at, ..Default::default() })).collect()
    }
    fn no_join(_: &str, _: &str, _: &Val, _: &Val) -> Option<(Val, bool)> {
        None
    }
    const R: Rules = Rules { deletes: false, now: None, join: &no_join };

    /// Sync one instance: take its changes, give it what is due.
    fn sync(st: &mut GroupState, id: &str, here: &mut Units, r: &Rules) -> Vec<Clash> {
        let c = pull(st, id, here, r);
        let due = due(st, id, here, |_| true);
        for (u, v) in &due {
            match v {
                Some(v) => drop(here.insert(u.clone(), v.clone())),
                None => drop(here.remove(u)),
            }
        }
        settle(st, id, &due.into_iter().map(|(u, _)| u).collect::<Vec<_>>(), here);
        c
    }
    fn get<'a>(u: &'a Units, k: &str) -> Option<&'a str> {
        u.get(k).map(|v| v.v.as_str())
    }

    #[test]
    fn the_newest_intentional_change_wins_per_key() {
        let mut st = GroupState::default();
        let mut a = units(&[("fov", "0", 1), ("vol", "1", 1), ("gui", "2", 1)]);
        let mut b = units(&[("fov", "9", 5), ("vol", "1", 5), ("own", "b", 5)]);
        sync(&mut st, "a", &mut a, &R);
        assert!(sync(&mut st, "b", &mut b, &R).is_empty(), "joining is not a conflict");
        assert_eq!((get(&b, "fov"), get(&b, "gui")), (Some("0"), Some("2")), "the group was there first");
        sync(&mut st, "a", &mut a, &R);
        assert_eq!(get(&a, "own"), Some("b"));

        // The game rewrote b's file later, but only the volume was changed there.
        a.insert("fov".into(), Val { v: "0.5".into(), at: 10, ..Default::default() });
        for v in b.values_mut() {
            v.at = 20;
        }
        b.get_mut("vol").unwrap().v = "0.3".into();
        assert!(sync(&mut st, "a", &mut a, &R).is_empty());
        assert!(sync(&mut st, "b", &mut b, &R).is_empty());
        sync(&mut st, "a", &mut a, &R);
        for u in [&a, &b] {
            assert_eq!((get(u, "fov"), get(u, "vol")), (Some("0.5"), Some("0.3")));
        }
    }

    #[test]
    fn conflicts_are_reported() {
        let mut st = GroupState::default();
        let mut a = units(&[("fov", "0", 1)]);
        let mut b = a.clone();
        sync(&mut st, "a", &mut a, &R);
        sync(&mut st, "b", &mut b, &R);
        a.insert("fov".into(), Val { v: "A".into(), at: 30, ..Default::default() });
        b.insert("fov".into(), Val { v: "B".into(), at: 20, ..Default::default() });
        sync(&mut st, "a", &mut a, &R);
        let c = sync(&mut st, "b", &mut b, &R);
        assert_eq!((c.len(), c[0].kept.as_ref().unwrap().v.as_str(), c[0].lost.as_ref().unwrap().v.as_str()), (1, "A", "B"));
        assert_eq!((c[0].kept_from.as_str(), c[0].lost_from.as_str()), ("a", "b"));
        assert_eq!(get(&b, "fov"), Some("A"));
        assert!(sync(&mut st, "b", &mut b, &R).is_empty(), "reported once");
    }

    #[test]
    fn deletions_stay_local_unless_asked() {
        for deletes in [false, true] {
            let r = Rules { deletes, ..R };
            let mut st = GroupState::default();
            let mut a = units(&[("s1", "x", 1), ("s2", "y", 1)]);
            let mut b = Units::new();
            sync(&mut st, "a", &mut a, &r);
            sync(&mut st, "b", &mut b, &r);
            a.remove("s1");
            sync(&mut st, "a", &mut a, &r);
            sync(&mut st, "b", &mut b, &r);
            sync(&mut st, "a", &mut a, &r);
            assert_eq!(get(&a, "s1"), None, "it does not come back where it was deleted");
            assert_eq!(get(&b, "s1").is_none(), deletes);
            // Somebody changes it: now it is news again.
            if !deletes {
                b.insert("s1".into(), Val { v: "x2".into(), at: 9, ..Default::default() });
                sync(&mut st, "b", &mut b, &r);
                sync(&mut st, "a", &mut a, &r);
                assert_eq!(get(&a, "s1"), Some("x2"));
            }
        }
    }

    #[test]
    fn a_value_that_cannot_be_written_is_offered_once() {
        let mut st = GroupState::default();
        let a = units(&[("gfx", "fabulous", 1)]);
        pull(&mut st, "a", &a, &R);
        let old = Units::new();
        pull(&mut st, "old", &old, &R);
        assert_eq!(due(&st, "old", &old, |_| true).len(), 1);
        // The old version could only store something else.
        let now = units(&[("gfx", "fancy", 2)]);
        settle(&mut st, "old", &["gfx".into()], &now);
        assert!(due(&st, "old", &now, |_| true).is_empty());
        pull(&mut st, "old", &now, &R);
        assert_eq!(st.shared["gfx"].val.as_ref().unwrap().v, "fabulous", "an approximation is not a change");
    }
}
