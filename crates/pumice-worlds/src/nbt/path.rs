//! Addresses inside a document, written like `Data.Player.Inventory[0].id`. Names with other
//! characters are quoted: `data."minecraft:overworld".total_ticks`.

use super::{Tag, snbt};
use pumice_base::prelude::*;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NbtPath(pub Vec<Seg>);

impl NbtPath {
    pub fn parse(s: &str) -> Result<Self> {
        let bad = |why: &str| Error::invalid(format!("\"{s}\" is not a valid NBT path: {why}"));
        let mut out = vec![];
        let mut rest = s.trim();
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('[') {
                let (n, r) = r.split_once(']').ok_or_else(|| bad("\"]\" is missing"))?;
                out.push(Seg::Index(n.trim().parse().map_err(|_| bad("list positions are whole numbers"))?));
                rest = r;
                continue;
            }
            if !out.is_empty() {
                rest = rest.strip_prefix('.').ok_or_else(|| bad("a dot is missing"))?;
            }
            if rest.starts_with(['"', '\'']) {
                let (key, used) = snbt::quoted_prefix(rest)?;
                out.push(Seg::Key(key));
                rest = &rest[used..];
            } else {
                let end = rest.find(['.', '[']).unwrap_or(rest.len());
                if end == 0 {
                    return Err(bad("a name is empty"));
                }
                out.push(Seg::Key(rest[..end].to_string()));
                rest = &rest[end..];
            }
        }
        Ok(Self(out))
    }

    pub fn child(&self, seg: Seg) -> Self {
        let mut v = self.0.clone();
        v.push(seg);
        Self(v)
    }

    /// The containing path and the last segment.
    pub fn split(&self) -> Option<(NbtPath, &Seg)> {
        let (last, head) = self.0.split_last()?;
        Some((Self(head.to_vec()), last))
    }

    fn missing(&self, upto: usize) -> Error {
        Error::not_found(format!("There is nothing at \"{}\"", Self(self.0[..=upto].to_vec())))
    }

    pub fn get<'a>(&self, root: &'a Tag) -> Result<&'a Tag> {
        let mut t = root;
        for (i, seg) in self.0.iter().enumerate() {
            t = match (t, seg) {
                (Tag::Compound(c), Seg::Key(k)) => c.get(k),
                (Tag::List(l), Seg::Index(n)) => l.get(*n),
                _ => None,
            }
            .ok_or_else(|| self.missing(i))?;
        }
        Ok(t)
    }

    pub fn get_mut<'a>(&self, root: &'a mut Tag) -> Result<&'a mut Tag> {
        let mut t = root;
        for (i, seg) in self.0.iter().enumerate() {
            t = match (t, seg) {
                (Tag::Compound(c), Seg::Key(k)) => c.get_mut(k),
                (Tag::List(l), Seg::Index(n)) => l.get_mut(*n),
                _ => None,
            }
            .ok_or_else(|| self.missing(i))?;
        }
        Ok(t)
    }
}

impl fmt::Display for NbtPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, seg) in self.0.iter().enumerate() {
            match seg {
                Seg::Index(n) => write!(f, "[{n}]")?,
                Seg::Key(k) => {
                    if i > 0 {
                        f.write_str(".")?;
                    }
                    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+')) {
                        f.write_str(k)?;
                    } else {
                        let mut q = String::new();
                        snbt::quote(&mut q, k);
                        f.write_str(&q)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_print_and_walk() {
        for s in ["", "Data", "Data.Player.Pos[1]", "a[0][2].b", r#"data."minecraft:over.world".x"#, r#"'say "x"'.b"#] {
            assert_eq!(NbtPath::parse(s).unwrap().to_string(), s);
        }
        for s in ["a..b", "a[x]", "a[1", "a[0]b", ".a", "\"open"] {
            assert!(NbtPath::parse(s).is_err(), "{s}");
        }
        let root = snbt::parse(r#"{a:[{b:5}],"x.y":{"":7}}"#).unwrap();
        let get = |p: &str| NbtPath::parse(p).unwrap().get(&root).cloned();
        assert_eq!(get("a[0].b").unwrap(), Tag::Int(5));
        assert_eq!(get(r#""x.y"."""#).unwrap(), Tag::Int(7));
        assert!(get("a[3].b").unwrap_err().message.contains("a[3]"));
        assert!(get("a.b").is_err());
    }
}
