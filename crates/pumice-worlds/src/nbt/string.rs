//! Java's modified UTF-8: NUL is two bytes and characters outside the BMP are surrogate pairs.

use std::borrow::Cow;

/// A string as stored in the file. Keeping the raw bytes makes round trips exact even when a mod
/// wrote something that is not valid text.
#[derive(Clone, PartialEq, Eq, Default, Hash)]
pub struct NbtStr(Box<[u8]>);

impl NbtStr {
    pub fn from_raw(bytes: &[u8]) -> Self {
        Self(bytes.into())
    }
    pub fn raw(&self) -> &[u8] {
        &self.0
    }
    /// Unpaired surrogates and garbage become U+FFFD.
    pub fn to_str(&self) -> Cow<'_, str> {
        // Standard UTF-8 rejects both special forms, so success means there is nothing to convert.
        match std::str::from_utf8(&self.0) {
            Ok(s) => Cow::Borrowed(s),
            Err(_) => Cow::Owned(decode(&self.0)),
        }
    }
}

impl From<&str> for NbtStr {
    fn from(s: &str) -> Self {
        if !s.bytes().any(|b| b == 0 || b >= 0xF0) {
            return Self(s.as_bytes().into());
        }
        let mut out = Vec::with_capacity(s.len() + 8);
        for c in s.chars() {
            match c {
                '\0' => out.extend([0xC0, 0x80]),
                c if (c as u32) < 0x10000 => out.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
                c => {
                    for unit in c.encode_utf16(&mut [0; 2]) {
                        let u = *unit;
                        out.extend([0xE0 | (u >> 12) as u8, 0x80 | (u >> 6 & 0x3F) as u8, 0x80 | (u & 0x3F) as u8]);
                    }
                }
            }
        }
        Self(out.into())
    }
}

impl PartialEq<str> for NbtStr {
    fn eq(&self, other: &str) -> bool {
        *self.0 == *other.as_bytes() || (!other.is_ascii() || other.contains('\0')) && self.to_str() == other
    }
}
impl PartialEq<&str> for NbtStr {
    fn eq(&self, other: &&str) -> bool {
        *self == **other
    }
}

impl std::fmt::Debug for NbtStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.to_str(), f)
    }
}

fn decode(b: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(b.len());
    let cont = |i: usize| b.get(i).filter(|c| **c & 0xC0 == 0x80).map(|c| u32::from(*c & 0x3F));
    let mut i = 0;
    while i < b.len() {
        let c = u32::from(b[i]);
        let (cp, len) = match c {
            0..0x80 => (Some(c), 1),
            0xC0..0xE0 => (cont(i + 1).map(|a| (c & 0x1F) << 6 | a), 2),
            0xE0..0xF0 => (cont(i + 1).zip(cont(i + 2)).map(|(a, d)| (c & 0x0F) << 12 | a << 6 | d), 3),
            // Not legal here, but some tools write plain UTF-8.
            0xF0..0xF8 => (
                cont(i + 1).zip(cont(i + 2)).zip(cont(i + 3)).map(|((a, d), e)| (c & 7) << 18 | a << 12 | d << 6 | e),
                4,
            ),
            _ => (None, 1),
        };
        match cp.and_then(|cp| if cp < 0x10000 { Some(Err(cp as u16)) } else { char::from_u32(cp).map(Ok) }) {
            Some(Err(unit)) => units.push(unit),
            Some(Ok(ch)) => units.extend(ch.encode_utf16(&mut [0; 2]).iter()),
            None => {
                units.push(0xFFFD);
                i += 1;
                continue;
            }
        }
        i += len;
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8() {
        let s = NbtStr::from("a\0ñ€😀");
        assert_eq!(s.raw(), b"a\xC0\x80\xC3\xB1\xE2\x82\xAC\xED\xA0\xBD\xED\xB8\x80");
        assert_eq!(s.to_str(), "a\0ñ€😀");
        assert!(s == "a\0ñ€😀");
        assert!(NbtStr::from_raw(b"Data") == *"Data");
        // A lone surrogate and a cut sequence are kept in the bytes and shown as replacements.
        let odd = NbtStr::from_raw(b"x\xED\xA0\xBDy\xE2\x82");
        assert_eq!(odd.to_str(), "x\u{FFFD}y\u{FFFD}\u{FFFD}");
        assert_eq!(NbtStr::from_raw("😀".as_bytes()).to_str(), "😀");
    }
}
