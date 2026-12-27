//! The file format of the index: plain little-endian numbers and short texts.
//!
//! A modpack has a few hundred of these files and every check reads all of them, so they hold hashes in
//! the place of names wherever a name is never shown.

/// Hash of a name, the same on every computer and in every version of Pumice with the same
/// [`super::FORMAT`].
pub type Key = u64;

const K: u64 = 0x9e37_79b9_7f4a_7c15;

pub fn key(s: &str) -> Key {
    let mut h = K ^ s.len() as u64;
    let (words, rest) = s.as_bytes().as_chunks::<8>();
    for w in words {
        h = mix(h ^ u64::from_le_bytes(*w));
    }
    let mut last = [0u8; 8];
    last[..rest.len()].copy_from_slice(rest);
    mix(h ^ u64::from_le_bytes(last))
}

fn mix(v: u64) -> u64 {
    let m = (v as u128).wrapping_mul(0xa076_1d64_78bd_642f_e703_7ed1_a0b4_28db);
    (m >> 64) as u64 ^ m as u64
}

/// A field or method: its name together with its descriptor.
pub fn member_key(name: Key, desc: Key) -> Key {
    mix(name.rotate_left(31) ^ desc)
}

pub fn member(name: &str, desc: &str) -> Key {
    member_key(key(name), key(desc))
}

/// Keys are already well spread, so a map can use them as they are.
#[derive(Default, Clone, Copy)]
pub struct AsIs(u64);

impl std::hash::Hasher for AsIs {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ *b as u64;
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = self.0.rotate_left(17) ^ v;
    }
}

pub type Build = std::hash::BuildHasherDefault<AsIs>;
pub type KeyMap<V> = std::collections::HashMap<Key, V, Build>;
pub type KeySet = std::collections::HashSet<Key, Build>;

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
}

/// Something that can be written to the index and read back.
pub trait Bin: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader) -> Option<Self>;
}

macro_rules! numbers {
    ($($t:ty),*) => {$(
        impl Bin for $t {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn get(r: &mut Reader) -> Option<Self> {
                Some(<$t>::from_le_bytes(r.take(size_of::<$t>())?.try_into().ok()?))
            }
        }
    )*};
}
numbers!(u8, u16, u32, u64, i32);

impl Bin for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(u8::get(r)? != 0)
    }
}

impl Bin for String {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = u32::get(r)? as usize;
        String::from_utf8(r.take(n)?.to_vec()).ok()
    }
}

impl<T: Bin> Bin for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(v) = self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(if bool::get(r)? { Some(T::get(r)?) } else { None })
    }
}

impl<T: Bin> Bin for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        self.iter().for_each(|v| v.put(out));
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = u32::get(r)? as usize;
        // A damaged file must not make us ask for all the memory: every item takes at least a byte.
        let mut out = Vec::with_capacity(n.min(r.0.len()).min(1 << 20));
        for _ in 0..n {
            out.push(T::get(r)?);
        }
        Some(out)
    }
}

/// A struct whose fields are written one after the other.
macro_rules! record {
    ($(#[$m:meta])* $v:vis struct $n:ident { $($(#[$fm:meta])* $fv:vis $f:ident: $t:ty,)* }) => {
        $(#[$m])*
        $v struct $n { $($(#[$fm])* $fv $f: $t,)* }
        impl $crate::compat::codec::Bin for $n {
            fn put(&self, out: &mut Vec<u8>) {
                $($crate::compat::codec::Bin::put(&self.$f, out);)*
            }
            fn get(r: &mut $crate::compat::codec::Reader) -> Option<Self> {
                Some(Self { $($f: $crate::compat::codec::Bin::get(r)?,)* })
            }
        }
    };
}
pub(crate) use record;

/// Texts in one block, each stored once.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Texts {
    all: String,
    ends: Vec<u32>,
}

impl Texts {
    pub fn get(&self, i: u32) -> &str {
        let from = if i == 0 { 0 } else { self.ends.get(i as usize - 1).copied().unwrap_or(0) };
        let to = self.ends.get(i as usize).copied().unwrap_or(from);
        self.all.get(from as usize..to as usize).unwrap_or_default()
    }
}

impl Bin for Texts {
    fn put(&self, out: &mut Vec<u8>) {
        self.all.put(out);
        self.ends.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self { all: Bin::get(r)?, ends: Bin::get(r)? })
    }
}

/// Collects [`Texts`].
#[derive(Default)]
pub struct Interner {
    texts: Texts,
    known: KeyMap<u32>,
}

impl Interner {
    pub fn add(&mut self, s: &str) -> u32 {
        self.add_keyed(key(s), s)
    }
    pub fn add_keyed(&mut self, k: Key, s: &str) -> u32 {
        *self.known.entry(k).or_insert_with(|| {
            self.texts.all.push_str(s);
            self.texts.ends.push(self.texts.all.len() as u32);
            self.texts.ends.len() as u32 - 1
        })
    }
    pub fn done(self) -> Texts {
        self.texts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    record! {
        #[derive(Debug, PartialEq, Clone)]
        struct Sample {
            a: u8,
            b: Option<String>,
            c: Vec<u64>,
            d: i32,
        }
    }

    #[test]
    fn round_trip_and_damage() {
        let s = Sample { a: 7, b: Some("ñandú".into()), c: vec![1, u64::MAX], d: -5 };
        let mut out = vec![];
        s.put(&mut out);
        assert_eq!(Sample::get(&mut Reader(&out)), Some(s.clone()));
        for i in 0..out.len() {
            assert_eq!(Sample::get(&mut Reader(&out[..i])), None);
        }
        let mut i = Interner::default();
        let ids = ["a", "bc", "a", ""].map(|s| i.add(s));
        assert_eq!(ids, [0, 1, 0, 2]);
        let t = i.done();
        assert_eq!((t.get(0), t.get(1), t.get(2), t.get(9)), ("a", "bc", "", ""));
    }

    #[test]
    fn keys_differ() {
        let names = ["", "a", "b", "ab", "ba", "aaaaaaaa", "aaaaaaaaa", "net/minecraft/class_1", "net/minecraft/class_2", "\0", "\0\0"];
        let mut seen = KeySet::default();
        assert!(names.iter().all(|n| seen.insert(key(n))));
        assert_ne!(member("a", "b"), member("b", "a"));
        // The format on disk depends on it.
        assert_eq!(key("net/minecraft/class_310"), key(&format!("net/minecraft/class_{}", 310)));
    }
}
