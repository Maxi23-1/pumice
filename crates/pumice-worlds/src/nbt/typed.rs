//! Typed JSON, for callers that would rather not build SNBT text:
//! `{"type": "int", "value": 5}`, `{"type": "list", "value": [{"type": ...}]}`,
//! `{"type": "compound", "value": {"name": {"type": ...}}}`. Longs may be strings, because
//! JavaScript numbers cannot hold all of them.

use super::{Compound, List, MAX_DEPTH, NbtStr, Tag, TagKind};
use pumice_base::prelude::*;

pub fn from_typed_json(v: &Value) -> Result<Tag> {
    from(v, 0)
}

fn from(v: &Value, depth: usize) -> Result<Tag> {
    if depth > MAX_DEPTH {
        return Err(Error::invalid("The value is nested too deeply"));
    }
    let kind: TagKind = v
        .get("type")
        .and_then(|t| serde_json::from_value(t.clone()).ok())
        .filter(|k| *k != TagKind::End)
        .ok_or_else(|| Error::invalid("A typed value needs a \"type\", such as \"int\" or \"string\""))?;
    let v = v.get("value").ok_or_else(|| Error::invalid("A typed value needs a \"value\""))?;
    let wrong = || Error::invalid(format!("{v} is not a valid {}", kind.label()));
    let int = |v: &Value| -> Result<i64> {
        v.as_i64().or_else(|| v.as_bool().map(i64::from)).or_else(|| v.as_str()?.parse().ok()).ok_or_else(wrong)
    };
    let float = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok()).ok_or_else(wrong);
    let items = || v.as_array().ok_or_else(wrong);
    Ok(match kind {
        TagKind::Byte => Tag::Byte(int(v)?.try_into().map_err(|_| wrong())?),
        TagKind::Short => Tag::Short(int(v)?.try_into().map_err(|_| wrong())?),
        TagKind::Int => Tag::Int(int(v)?.try_into().map_err(|_| wrong())?),
        TagKind::Long => Tag::Long(int(v)?),
        TagKind::Float => Tag::Float(float(v)? as f32),
        TagKind::Double => Tag::Double(float(v)?),
        TagKind::String => Tag::String(NbtStr::from(v.as_str().ok_or_else(wrong)?)),
        TagKind::ByteArray => Tag::ByteArray(
            items()?.iter().map(|x| i8::try_from(int(x)?).map_err(|_| wrong())).collect::<Result<_>>()?,
        ),
        TagKind::IntArray => Tag::IntArray(
            items()?.iter().map(|x| i32::try_from(int(x)?).map_err(|_| wrong())).collect::<Result<_>>()?,
        ),
        TagKind::LongArray => Tag::LongArray(items()?.iter().map(int).collect::<Result<_>>()?),
        TagKind::List => {
            Tag::List(List::from_items(items()?.iter().map(|x| from(x, depth + 1)).collect::<Result<_>>()?)?)
        }
        TagKind::Compound => {
            let mut c = Compound::new();
            for (k, x) in v.as_object().ok_or_else(wrong)? {
                c.set(k, from(x, depth + 1)?);
            }
            Tag::Compound(c)
        }
        TagKind::End => return Err(wrong()),
    })
}

pub fn to_typed_json(tag: &Tag) -> Value {
    let value = match tag {
        Tag::Byte(v) => json!(v),
        Tag::Short(v) => json!(v),
        Tag::Int(v) => json!(v),
        Tag::Long(v) => json!(v.to_string()),
        Tag::Float(v) if v.is_finite() => json!(v),
        Tag::Float(v) => json!(v.to_string()),
        Tag::Double(v) if v.is_finite() => json!(v),
        Tag::Double(v) => json!(v.to_string()),
        Tag::String(s) => json!(s.to_str()),
        Tag::ByteArray(a) => json!(a),
        Tag::IntArray(a) => json!(a),
        Tag::LongArray(a) => a.iter().map(|v| json!(v.to_string())).collect(),
        Tag::List(l) => l.items().iter().map(to_typed_json).collect(),
        Tag::Compound(c) => {
            Value::Object(c.iter().map(|(k, v)| (k.to_str().into_owned(), to_typed_json(v))).collect())
        }
    };
    json!({ "type": tag.kind(), "value": value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::snbt;

    #[test]
    fn json_round_trip() {
        let t = snbt::parse("{a:9223372036854775807L,b:[1.5f],c:[B;1b],d:{e:x},f:1b,g:[L;5L]}").unwrap();
        assert_eq!(from_typed_json(&to_typed_json(&t)).unwrap(), t);
        assert!(from_typed_json(&json!({"type": "byte", "value": 300})).is_err());
        assert!(from_typed_json(&json!({"type": "end", "value": 0})).is_err());
        assert!(from_typed_json(&json!({"value": 1})).is_err());
        assert_eq!(from_typed_json(&json!({"type": "byte", "value": true})).unwrap(), Tag::Byte(1));
    }
}
