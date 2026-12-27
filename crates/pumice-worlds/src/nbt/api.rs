//! `nbt.*` methods.

use super::diff::{NbtChange, diff};
use super::path::Seg;
use super::store::{Located, NbtBackup, NbtTarget};
use super::{Compression, NbtPath, Tag, TagKind, from_typed_json, snbt};
use pumice_base::prelude::*;

/// Longest SNBT returned for editing.
const MAX_SNBT: usize = 2 * 1024 * 1024;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtReadParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    /// Where to start, for example `Data.Player`. Empty for the whole document.
    #[serde(default)]
    pub at: String,
    /// Levels of children to include. Defaults to 1.
    pub depth: Option<u32>,
    /// Children per level. Defaults to 200, at most 5000.
    pub limit: Option<u32>,
    /// Also return the SNBT text of the starting tag.
    #[serde(default)]
    pub snbt: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtChildrenParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub offset: u32,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtNode {
    /// Use it in `at` and in edits.
    pub path: String,
    /// Name inside a compound; absent for list items and the root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub kind: TagKind,
    /// Element type of a list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_kind: Option<TagKind>,
    /// Short readable value.
    pub preview: String,
    /// Number of children, for containers and arrays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// The first children, when they were asked for. `count` tells how many there are in total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<NbtNode>>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtDocument {
    /// The file, relative to the game folder, with `#x,z` for a chunk.
    pub file: String,
    pub compression: Compression,
    pub size: usize,
    pub root: NbtNode,
    pub snbt: Option<String>,
    /// The world is open in a game, so edits will be refused.
    pub locked: bool,
    pub backups: usize,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct NbtChildren {
    pub total: usize,
    pub items: Vec<NbtNode>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtSearchParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    /// Looked for in names and in values, ignoring case.
    pub query: String,
    pub limit: Option<u32>,
}

/// SNBT text, or a type and a JSON value.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NbtValue {
    Snbt {
        snbt: String,
    },
    Typed {
        #[serde(rename = "type")]
        kind: TagKind,
        /// Longs may be strings. Lists hold typed values, compounds map names to typed values.
        value: Value,
    },
}

impl NbtValue {
    pub fn tag(&self) -> Result<Tag> {
        match self {
            Self::Snbt { snbt } => snbt::parse(snbt),
            Self::Typed { kind, value } => from_typed_json(&json!({ "type": kind, "value": value })),
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NbtEdit {
    /// Replace a value, or add a name to a compound.
    Set { path: String, value: NbtValue },
    /// Add a new name to a compound, or an item before a position of a list.
    Insert { path: String, value: NbtValue },
    /// Add an item at the end of the list at `path`.
    Append { path: String, value: NbtValue },
    Remove { path: String },
    /// Give an entry of a compound another name, keeping its place.
    Rename { path: String, name: String },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtApplyParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    /// Applied in order. If one fails, nothing is written.
    pub edits: Vec<NbtEdit>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct NbtApplied {
    /// False when the edits left the file as it was.
    pub changed: bool,
    pub backup: Option<NbtBackup>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtUndoParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    /// Undo even if the file changed after the edit.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtDiffParams {
    #[serde(flatten)]
    pub target: NbtTarget,
    /// Backup id. Defaults to the newest one.
    pub backup: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct NbtDiff {
    pub backup: NbtBackup,
    pub changes: Vec<NbtChange>,
    /// There are more changes than the limit.
    pub more: bool,
}

fn node(path: NbtPath, tag: &Tag, depth: u32, limit: usize) -> NbtNode {
    let name = match path.0.last() {
        Some(Seg::Key(k)) => Some(k.clone()),
        _ => None,
    };
    NbtNode {
        kind: tag.kind(),
        item_kind: if let Tag::List(l) = tag { Some(l.kind()) } else { None },
        preview: snbt::preview(tag, 160),
        count: tag.child_count(),
        children: (depth > 0 && tag.child_count().is_some()).then(|| children(&path, tag, 0, limit, depth - 1)),
        path: path.to_string(),
        name,
    }
}

fn children(path: &NbtPath, tag: &Tag, offset: usize, limit: usize, depth: u32) -> Vec<NbtNode> {
    let item = |i: usize, t: &Tag| node(path.child(Seg::Index(i)), t, depth, limit);
    macro_rules! array {
        ($a:expr, $v:ident) => {
            $a.iter().enumerate().skip(offset).take(limit).map(|(i, v)| item(i, &Tag::$v(*v))).collect()
        };
    }
    match tag {
        Tag::Compound(c) => c
            .iter()
            .skip(offset)
            .take(limit)
            .map(|(k, v)| node(path.child(Seg::Key(k.to_str().into_owned())), v, depth, limit))
            .collect(),
        Tag::List(l) => l.items().iter().enumerate().skip(offset).take(limit).map(|(i, t)| item(i, t)).collect(),
        Tag::ByteArray(a) => array!(a, Byte),
        Tag::IntArray(a) => array!(a, Int),
        Tag::LongArray(a) => array!(a, Long),
        _ => vec![],
    }
}

fn search(root: &Tag, query: &str, limit: usize) -> Vec<NbtNode> {
    fn walk(path: &NbtPath, tag: &Tag, q: &str, limit: usize, out: &mut Vec<NbtNode>) {
        if out.len() >= limit {
            return;
        }
        let name_hit = matches!(path.0.last(), Some(Seg::Key(k)) if k.to_lowercase().contains(q));
        let value_hit = match tag {
            Tag::String(s) => s.to_str().to_lowercase().contains(q),
            t if t.child_count().is_none() => snbt::print(t).to_lowercase().trim_end_matches(char::is_alphabetic) == q,
            _ => false,
        };
        if name_hit || value_hit {
            out.push(node(path.clone(), tag, 0, 0));
        }
        match tag {
            Tag::Compound(c) => {
                for (k, v) in c.iter() {
                    walk(&path.child(Seg::Key(k.to_str().into_owned())), v, q, limit, out);
                }
            }
            Tag::List(l) => {
                for (i, v) in l.items().iter().enumerate() {
                    walk(&path.child(Seg::Index(i)), v, q, limit, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(&NbtPath::default(), root, &query.trim().to_lowercase(), limit, &mut out);
    out
}

/// Apply one edit to a tree.
pub fn apply(root: &mut Tag, edit: &NbtEdit) -> Result<()> {
    match edit {
        NbtEdit::Set { path, value } => put(root, path, value.tag()?, false),
        NbtEdit::Insert { path, value } => put(root, path, value.tag()?, true),
        NbtEdit::Append { path, value } => {
            let value = value.tag()?;
            let at = NbtPath::parse(path)?;
            let slot = at.get_mut(root)?;
            let n = slot.child_count().unwrap_or(0);
            match slot {
                Tag::List(l) => l.push(value),
                Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => array_put(slot, n, &value, true),
                other => Err(Error::invalid(format!("\"{path}\" is a {}, not a list", other.kind().label()))),
            }
        }
        NbtEdit::Remove { path } => {
            let at = NbtPath::parse(path)?;
            let (parent, last) = at.split().ok_or_else(|| Error::invalid("The root cannot be removed"))?;
            let gone = match (parent.get_mut(root)?, last) {
                (Tag::Compound(c), Seg::Key(k)) => c.remove(k).is_some(),
                (Tag::List(l), Seg::Index(i)) => l.remove(*i).is_some(),
                (Tag::ByteArray(a), Seg::Index(i)) if *i < a.len() => a.splice(*i..*i + 1, []).next().is_some(),
                (Tag::IntArray(a), Seg::Index(i)) if *i < a.len() => a.splice(*i..*i + 1, []).next().is_some(),
                (Tag::LongArray(a), Seg::Index(i)) if *i < a.len() => a.splice(*i..*i + 1, []).next().is_some(),
                _ => false,
            };
            if gone { Ok(()) } else { Err(Error::not_found(format!("There is nothing at \"{path}\""))) }
        }
        NbtEdit::Rename { path, name } => {
            let at = NbtPath::parse(path)?;
            let (parent, last) = at.split().ok_or_else(|| Error::invalid("The root cannot be renamed"))?;
            let (Tag::Compound(c), Seg::Key(old)) = (parent.get_mut(root)?, last) else {
                return Err(Error::invalid("Only entries of a compound have a name"));
            };
            if old == name {
                return Ok(());
            }
            if c.contains(name) {
                return Err(Error::conflict(format!("There is already an entry called \"{name}\"")));
            }
            let i = c.position(old).ok_or_else(|| Error::not_found(format!("There is nothing at \"{path}\"")))?;
            c.0[i].0 = name.as_str().into();
            Ok(())
        }
    }
}

fn put(root: &mut Tag, path: &str, value: Tag, insert: bool) -> Result<()> {
    let at = NbtPath::parse(path)?;
    let Some((parent, last)) = at.split() else {
        if !matches!(value, Tag::Compound(_)) {
            return Err(Error::invalid("The root must stay a compound"));
        }
        *root = value;
        return Ok(());
    };
    match (parent.get_mut(root)?, last) {
        (Tag::Compound(c), Seg::Key(k)) => {
            if insert && c.contains(k) {
                return Err(Error::conflict(format!("There is already an entry called \"{k}\"")));
            }
            c.set(k, value);
            Ok(())
        }
        (Tag::List(l), Seg::Index(i)) => if insert { l.insert(*i, value) } else { l.set(*i, value) },
        (slot @ (Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_)), Seg::Index(i)) => {
            array_put(slot, *i, &value, insert)
        }
        (other, _) => Err(Error::invalid(format!("\"{path}\" does not fit in a {}", other.kind().label()))),
    }
}

fn array_put(slot: &mut Tag, i: usize, value: &Tag, insert: bool) -> Result<()> {
    fn go<T: TryFrom<i64>>(a: &mut Vec<T>, i: usize, v: i64, insert: bool) -> Result<()> {
        let v = T::try_from(v).map_err(|_| Error::invalid(format!("{v} does not fit in this array")))?;
        if insert && i <= a.len() {
            a.insert(i, v);
        } else {
            *a.get_mut(i).ok_or_else(|| Error::not_found(format!("The array has no item {i}")))? = v;
        }
        Ok(())
    }
    let v = value.as_i64().ok_or_else(|| Error::invalid("Arrays only hold whole numbers"))?;
    match slot {
        Tag::ByteArray(a) => go(a, i, v, insert),
        Tag::IntArray(a) => go(a, i, v, insert),
        Tag::LongArray(a) => go(a, i, v, insert),
        _ => Err(Error::internal("Not an array")),
    }
}

fn cap(limit: Option<u32>, default: u32) -> usize {
    limit.unwrap_or(default).clamp(1, 5000) as usize
}

pub fn read(ctx: &App, p: &NbtReadParams) -> Result<NbtDocument> {
    let loc = Located::find(ctx, &p.target)?;
    let doc = loc.load()?;
    let at = NbtPath::parse(&p.at)?;
    let tag = at.get(&doc.root)?;
    let text = if p.snbt {
        let s = snbt::print_pretty(tag);
        if s.len() > MAX_SNBT {
            return Err(Error::invalid("This tag is too large to show as text").hint("Open one of its children instead."));
        }
        Some(s)
    } else {
        None
    };
    Ok(NbtDocument {
        file: loc.key.clone(),
        compression: doc.compression,
        size: doc.to_raw()?.len(),
        root: node(at.clone(), tag, p.depth.unwrap_or(1).min(16), cap(p.limit, 200)),
        snbt: text,
        locked: loc.world.as_ref().is_some_and(|w| w.is_open()),
        backups: loc.backups(ctx).len(),
    })
}

fn changed(ctx: &App, loc: &Located) {
    if loc.world.is_some() {
        ctx.events.emit(Event::WorldsChanged { instance: loc.instance.clone() });
    } else if loc.key == "servers.dat" {
        ctx.events.emit(Event::ServersChanged { instance: Some(loc.instance.clone()) });
    }
}

pub fn register(r: &mut Registry) {
    r.add(
        "nbt.read",
        Scope::WorldsRead,
        "Open an NBT file, a world's level.dat, a player or a chunk as a lazy tree.",
        |ctx, p: NbtReadParams| fsx::blocking(move || read(&ctx, &p)),
    );
    r.add(
        "nbt.children",
        Scope::WorldsRead,
        "List children of a tag, page by page.",
        |ctx, p: NbtChildrenParams| {
            fsx::blocking(move || {
                let doc = Located::find(&ctx, &p.target)?.load()?;
                let at = NbtPath::parse(&p.at)?;
                let tag = at.get(&doc.root)?;
                Ok(NbtChildren {
                    total: tag.child_count().unwrap_or(0),
                    items: children(&at, tag, p.offset as usize, cap(p.limit, 200), 0),
                })
            })
        },
    );
    r.add(
        "nbt.search",
        Scope::WorldsRead,
        "Find tags by name or value.",
        |ctx, p: NbtSearchParams| {
            fsx::blocking(move || {
                if p.query.trim().is_empty() {
                    return Ok(vec![]);
                }
                let doc = Located::find(&ctx, &p.target)?.load()?;
                Ok(search(&doc.root, &p.query, cap(p.limit, 200)))
            })
        },
    );
    r.add(
        "nbt.apply",
        Scope::WorldsWrite,
        "Edit an NBT file. Makes a backup first, and refuses while the world is open in the game.",
        |ctx, p: NbtApplyParams| {
            fsx::blocking(move || {
                let loc = Located::find(&ctx, &p.target)?;
                let label = match p.edits.as_slice() {
                    [NbtEdit::Set { path, .. }] => format!("Set {path}"),
                    [NbtEdit::Insert { path, .. } | NbtEdit::Append { path, .. }] => format!("Add to {path}"),
                    [NbtEdit::Remove { path }] => format!("Remove {path}"),
                    [NbtEdit::Rename { path, name }] => format!("Rename {path} to {name}"),
                    many => format!("{} edits", many.len()),
                };
                let backup = loc.edit(&ctx, &label, |doc| p.edits.iter().try_for_each(|e| apply(&mut doc.root, e)))?;
                if backup.is_some() {
                    changed(&ctx, &loc);
                }
                Ok(NbtApplied { changed: backup.is_some(), backup })
            })
        },
    );
    r.add(
        "nbt.undo",
        Scope::WorldsWrite,
        "Restore the file as it was before the last edit made here. Can be repeated.",
        |ctx, p: NbtUndoParams| {
            fsx::blocking(move || {
                let loc = Located::find(&ctx, &p.target)?;
                let b = loc.undo(&ctx, p.force)?;
                changed(&ctx, &loc);
                Ok(b)
            })
        },
    );
    r.add(
        "nbt.backups",
        Scope::WorldsRead,
        "Automatic backups of an NBT file, newest first.",
        |ctx, p: NbtTarget| fsx::blocking(move || Ok(Located::find(&ctx, &p)?.backups(&ctx))),
    );
    r.add(
        "nbt.diff",
        Scope::WorldsRead,
        "What changed between a backup and the current file.",
        |ctx, p: NbtDiffParams| {
            fsx::blocking(move || {
                let loc = Located::find(&ctx, &p.target)?;
                let backup = loc.backup(&ctx, p.backup.as_deref())?;
                let old = loc.read_backup(&ctx, &backup)?;
                let (changes, more) = diff(&old.root, &loc.load()?.root, cap(p.limit, 500));
                Ok(NbtDiff { backup, changes, more })
            })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, edits: Value) -> Result<String> {
        let mut t = snbt::parse(src)?;
        for e in serde_json::from_value::<Vec<NbtEdit>>(edits).unwrap() {
            apply(&mut t, &e)?;
        }
        Ok(snbt::print(&t))
    }

    #[test]
    fn edits() {
        let out = run(
            "{a:1,l:[1,2],arr:[I;5,6],c:{x:1b}}",
            json!([
                {"op": "set", "path": "a", "value": {"snbt": "2L"}},
                {"op": "set", "path": "new", "value": {"type": "string", "value": "hi"}},
                {"op": "insert", "path": "l[0]", "value": {"snbt": "9"}},
                {"op": "append", "path": "l", "value": {"snbt": "7"}},
                {"op": "remove", "path": "l[1]"},
                {"op": "set", "path": "arr[1]", "value": {"snbt": "8"}},
                {"op": "append", "path": "arr", "value": {"snbt": "3"}},
                {"op": "remove", "path": "arr[0]"},
                {"op": "rename", "path": "c.x", "name": "y"},
            ]),
        );
        assert_eq!(out.unwrap(), r#"{a:2L,l:[9,2,7],arr:[I;8,3],c:{y:1b},new:"hi"}"#);
        for bad in [
            json!([{"op": "set", "path": "l[0]", "value": {"snbt": "text"}}]),
            json!([{"op": "set", "path": "l[5]", "value": {"snbt": "1"}}]),
            json!([{"op": "remove", "path": "zzz"}]),
            json!([{"op": "insert", "path": "a", "value": {"snbt": "1"}}]),
            json!([{"op": "rename", "path": "a", "name": "b"}]),
            json!([{"op": "remove", "path": ""}]),
        ] {
            assert!(run("{a:1,b:2,l:[1,2]}", bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn lazy_nodes_and_search() {
        let t = snbt::parse("{list:[1,2,3,4,5],p:{Health:20.0f,name:\"Steve\"},n:42}").unwrap();
        let n = node(NbtPath::default(), &t, 1, 2);
        let kids = n.children.unwrap();
        assert_eq!((n.count, kids.len()), (Some(3), 2));
        assert!(kids[0].children.is_none());
        let hits = |q: &str| search(&t, q, 10).into_iter().map(|n| n.path).collect::<Vec<_>>();
        assert_eq!(hits("health"), ["p.Health"]);
        assert_eq!(hits("STEVE"), ["p.name"]);
        assert_eq!(hits("42"), ["n"]);
        assert_eq!(hits("2"), ["list[1]"]);
    }
}
