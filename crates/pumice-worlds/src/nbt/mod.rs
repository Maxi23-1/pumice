//! NBT, the binary format behind level.dat, player files, chunks and servers.dat.
//!
//! The model is lossless: entry order, empty-list types, duplicate keys and even invalid strings
//! survive a read and a write. A file that was not edited is written back byte for byte (the
//! payload; gzip and zlib containers are compressed again).

pub(crate) mod api;
pub mod diff;
mod io;
pub mod path;
pub mod snbt;
pub mod store;
mod string;
mod typed;

pub use io::{Compression, NbtFile, find_long};
pub use path::NbtPath;
pub use string::NbtStr;
pub use typed::{from_typed_json, to_typed_json};

use pumice_base::prelude::*;

/// Deepest nesting accepted, the same limit as the game.
pub const MAX_DEPTH: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TagKind {
    /// Only the element type of an empty list.
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
    LongArray = 12,
}

impl TagKind {
    pub fn from_id(id: u8) -> Option<Self> {
        use TagKind::*;
        [End, Byte, Short, Int, Long, Float, Double, ByteArray, String, List, Compound, IntArray, LongArray]
            .get(id as usize)
            .copied()
    }
    pub fn is_container(self) -> bool {
        matches!(self, Self::List | Self::Compound | Self::ByteArray | Self::IntArray | Self::LongArray)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(NbtStr),
    List(List),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

/// A list. `kind` is kept because empty lists still declare an element type.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    kind: TagKind,
    items: Vec<Tag>,
}

impl Default for List {
    fn default() -> Self {
        Self { kind: TagKind::End, items: vec![] }
    }
}

impl List {
    pub fn new(kind: TagKind) -> Self {
        Self { kind, items: vec![] }
    }
    /// All items must have the same type.
    pub fn from_items(items: Vec<Tag>) -> Result<Self> {
        let mut list = List::default();
        for (i, t) in items.into_iter().enumerate() {
            list.insert(i, t)?;
        }
        Ok(list)
    }
    pub fn strings<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Self {
        Self { kind: TagKind::String, items: items.into_iter().map(|s| Tag::from(s.as_ref())).collect() }
    }
    pub fn kind(&self) -> TagKind {
        self.kind
    }
    pub fn items(&self) -> &[Tag] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn get(&self, i: usize) -> Option<&Tag> {
        self.items.get(i)
    }
    /// Changing the type of a single-item list through this is a bug of the caller; use `set`.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut Tag> {
        self.items.get_mut(i)
    }
    pub fn set(&mut self, i: usize, tag: Tag) -> Result<()> {
        if i >= self.items.len() {
            return Err(Error::not_found(format!("The list has no item {i}")));
        }
        if self.items.len() == 1 {
            self.kind = tag.kind();
        }
        self.check(&tag)?;
        self.items[i] = tag;
        Ok(())
    }
    pub fn insert(&mut self, i: usize, tag: Tag) -> Result<()> {
        if i > self.items.len() {
            return Err(Error::not_found(format!("The list has only {} items", self.items.len())));
        }
        if self.items.is_empty() {
            self.kind = tag.kind();
        }
        self.check(&tag)?;
        self.items.insert(i, tag);
        Ok(())
    }
    pub fn push(&mut self, tag: Tag) -> Result<()> {
        self.insert(self.items.len(), tag)
    }
    pub fn remove(&mut self, i: usize) -> Option<Tag> {
        (i < self.items.len()).then(|| self.items.remove(i))
    }
    fn check(&self, tag: &Tag) -> Result<()> {
        if self.kind == tag.kind() {
            return Ok(());
        }
        Err(Error::invalid(format!("This list holds {} values, not {}", self.kind.label(), tag.kind().label()))
            .hint("Every item of an NBT list must have the same type."))
    }
}

impl TagKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::End => "no",
            Self::Byte => "byte",
            Self::Short => "short",
            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
            Self::ByteArray => "byte array",
            Self::String => "string",
            Self::List => "list",
            Self::Compound => "compound",
            Self::IntArray => "int array",
            Self::LongArray => "long array",
        }
    }
}

/// Named tags in file order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compound(pub(crate) Vec<(NbtStr, Tag)>);

impl Compound {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &(NbtStr, Tag)> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn position(&self, key: &str) -> Option<usize> {
        self.0.iter().position(|(k, _)| k == key)
    }
    pub fn contains(&self, key: &str) -> bool {
        self.position(key).is_some()
    }
    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// Replace in place, or append.
    pub fn set(&mut self, key: &str, tag: impl Into<Tag>) {
        let tag = tag.into();
        match self.get_mut(key) {
            Some(t) => *t = tag,
            None => self.0.push((NbtStr::from(key), tag)),
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        self.position(key).map(|i| self.0.remove(i).1)
    }
    pub fn compound(&self, key: &str) -> Option<&Compound> {
        self.get(key)?.as_compound()
    }
    pub fn compound_mut(&mut self, key: &str) -> Option<&mut Compound> {
        self.get_mut(key)?.as_compound_mut()
    }
    /// The compound called `key`, created when it is missing or something else.
    pub fn compound_or_new(&mut self, key: &str) -> &mut Compound {
        let i = match self.position(key) {
            Some(i) => i,
            None => {
                self.0.push((NbtStr::from(key), Tag::Compound(Compound::new())));
                self.0.len() - 1
            }
        };
        let slot = &mut self.0[i].1;
        if !matches!(slot, Tag::Compound(_)) {
            *slot = Tag::Compound(Compound::new());
        }
        match slot {
            Tag::Compound(c) => c,
            _ => unreachable!("the slot was just made a compound"),
        }
    }
    pub fn list(&self, key: &str) -> Option<&List> {
        match self.get(key)? {
            Tag::List(l) => Some(l),
            _ => None,
        }
    }
    pub fn str(&self, key: &str) -> Option<String> {
        match self.get(key)? {
            Tag::String(s) => Some(s.to_str().into_owned()),
            _ => None,
        }
    }
    /// Any whole number, widened.
    pub fn int(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }
    pub fn float(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        self.int(key).map(|v| v != 0)
    }
}

impl Tag {
    pub fn kind(&self) -> TagKind {
        match self {
            Tag::Byte(_) => TagKind::Byte,
            Tag::Short(_) => TagKind::Short,
            Tag::Int(_) => TagKind::Int,
            Tag::Long(_) => TagKind::Long,
            Tag::Float(_) => TagKind::Float,
            Tag::Double(_) => TagKind::Double,
            Tag::ByteArray(_) => TagKind::ByteArray,
            Tag::String(_) => TagKind::String,
            Tag::List(_) => TagKind::List,
            Tag::Compound(_) => TagKind::Compound,
            Tag::IntArray(_) => TagKind::IntArray,
            Tag::LongArray(_) => TagKind::LongArray,
        }
    }
    pub fn as_compound(&self) -> Option<&Compound> {
        if let Tag::Compound(c) = self { Some(c) } else { None }
    }
    pub fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        if let Tag::Compound(c) = self { Some(c) } else { None }
    }
    pub fn as_i64(&self) -> Option<i64> {
        Some(match self {
            Tag::Byte(v) => (*v).into(),
            Tag::Short(v) => (*v).into(),
            Tag::Int(v) => (*v).into(),
            Tag::Long(v) => *v,
            _ => return None,
        })
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Tag::Float(v) => Some((*v).into()),
            Tag::Double(v) => Some(*v),
            other => other.as_i64().map(|v| v as f64),
        }
    }
    /// Number of direct children, for containers and arrays.
    pub fn child_count(&self) -> Option<usize> {
        Some(match self {
            Tag::List(l) => l.len(),
            Tag::Compound(c) => c.len(),
            Tag::ByteArray(a) => a.len(),
            Tag::IntArray(a) => a.len(),
            Tag::LongArray(a) => a.len(),
            _ => return None,
        })
    }
}

macro_rules! from {
    ($($t:ty => $v:ident),*) => { $(impl From<$t> for Tag { fn from(v: $t) -> Self { Tag::$v(v) } })* };
}
from!(i8 => Byte, i16 => Short, i32 => Int, i64 => Long, f32 => Float, f64 => Double, NbtStr => String, List => List,
      Compound => Compound, Vec<i8> => ByteArray, Vec<i32> => IntArray, Vec<i64> => LongArray);
impl From<bool> for Tag {
    fn from(v: bool) -> Self {
        Tag::Byte(v.into())
    }
}
impl From<&str> for Tag {
    fn from(v: &str) -> Self {
        Tag::String(v.into())
    }
}
