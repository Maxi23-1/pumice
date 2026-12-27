//! Structural comparison of two documents.

use super::path::Seg;
use super::{Compound, NbtPath, NbtStr, Tag, snbt};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NbtChangeKind {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NbtChange {
    pub path: String,
    pub kind: NbtChangeKind,
    /// Shortened SNBT.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// Changes from `a` to `b`. Stops after `limit`; the flag tells whether there were more.
pub fn diff(a: &Tag, b: &Tag, limit: usize) -> (Vec<NbtChange>, bool) {
    let mut out = vec![];
    walk(&NbtPath::default(), a, b, limit + 1, &mut out);
    let more = out.len() > limit;
    out.truncate(limit);
    (out, more)
}

fn same(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        // NaN equals itself here.
        (Tag::Float(x), Tag::Float(y)) => x.to_bits() == y.to_bits(),
        (Tag::Double(x), Tag::Double(y)) => x.to_bits() == y.to_bits(),
        _ => a == b,
    }
}

fn walk(at: &NbtPath, a: &Tag, b: &Tag, limit: usize, out: &mut Vec<NbtChange>) {
    if out.len() >= limit {
        return;
    }
    match (a, b) {
        (Tag::Compound(x), Tag::Compound(y)) => compounds(at, x, y, limit, out),
        (Tag::List(x), Tag::List(y)) => {
            for i in 0..x.len().max(y.len()) {
                let p = at.child(Seg::Index(i));
                match (x.get(i), y.get(i)) {
                    (Some(v), Some(w)) => walk(&p, v, w, limit, out),
                    (v, w) => add(&p, v, w, limit, out),
                }
            }
        }
        _ if same(a, b) => {}
        _ => add(at, Some(a), Some(b), limit, out),
    }
}

fn compounds(at: &NbtPath, x: &Compound, y: &Compound, limit: usize, out: &mut Vec<NbtChange>) {
    let key = |k: &NbtStr| at.child(Seg::Key(k.to_str().into_owned()));
    for (k, v) in x.iter().filter(|(k, _)| !y.contains(&k.to_str())) {
        add(&key(k), Some(v), None, limit, out);
    }
    for (k, v) in y.iter().filter(|(k, _)| !x.contains(&k.to_str())) {
        add(&key(k), None, Some(v), limit, out);
    }
    for (k, v) in x.iter() {
        if let Some(w) = y.get(&k.to_str()) {
            walk(&key(k), v, w, limit, out);
        }
    }
}

#[inline(never)]
fn add(path: &NbtPath, before: Option<&Tag>, after: Option<&Tag>, limit: usize, out: &mut Vec<NbtChange>) {
    if out.len() >= limit {
        return;
    }
    let kind = match (before, after) {
        (None, _) => NbtChangeKind::Added,
        (_, None) => NbtChangeKind::Removed,
        _ => NbtChangeKind::Changed,
    };
    let show = |t: &Tag| snbt::preview(t, 200);
    out.push(NbtChange { path: path.to_string(), kind, before: before.map(show), after: after.map(show) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_kind() {
        let a = snbt::parse("{x:1,gone:2b,l:[1,2,3],n:{k:a}}").unwrap();
        let b = snbt::parse("{x:1L,new:5,l:[1,9],n:{k:a}}").unwrap();
        let (d, more) = diff(&a, &b, 100);
        let got: Vec<_> = d.iter().map(|c| (c.path.as_str(), c.kind)).collect();
        use NbtChangeKind::*;
        assert_eq!(got, [("gone", Removed), ("new", Added), ("x", Changed), ("l[1]", Changed), ("l[2]", Removed)]);
        assert!(!more);
        assert!(diff(&a, &b, 2).1);
        assert!(diff(&a, &a, 10).0.is_empty());
    }
}
