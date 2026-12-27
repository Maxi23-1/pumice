//! Combining the files that the game combines.
//!
//! The rules below were checked against the 26.4.1 client. When several packs hold the same path
//! the game reads all of them for `lang`, `sounds.json`, `atlases`, `font` and `blockstates`, so a
//! merged pack has to combine them to look the same. For item definitions, item model overrides,
//! splashes and regional warnings the game only reads the top pack. Combining those is an extra:
//! it lets two packs that add variants of the same item work together.

use crate::lenient;
use crate::paths::MergeKind;
use pumice_base::prelude::*;
use serde_json::Map;
use std::collections::HashSet;

/// One version of a file.
pub struct Input {
    /// Index of the source, 0 for the top one.
    pub source: usize,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Merged {
    pub bytes: Vec<u8>,
    /// Sources that contributed, highest priority first. A single one means "used as it is".
    pub used: Vec<usize>,
    /// Sources whose file could not be read, and why.
    pub broken: Vec<(usize, String)>,
}

/// Merge `inputs`, ordered from the highest priority to the lowest. `path` names the item for item
/// definitions, and `vanilla` is the game's own version of the file when it is known.
pub fn merge(kind: MergeKind, path: &str, inputs: Vec<Input>, vanilla: Option<&[u8]>) -> Result<Merged> {
    match kind {
        MergeKind::Override => {}
        MergeKind::LangLines => return Ok(lang_lines(inputs)),
        MergeKind::Splashes => return Ok(splashes(inputs)),
        _ => return json_files(kind, path, inputs, vanilla),
    }
    let first = inputs.into_iter().next().ctx("Nothing to merge")?;
    Ok(Merged { bytes: first.bytes, used: vec![first.source], broken: vec![] })
}

fn json_files(kind: MergeKind, path: &str, inputs: Vec<Input>, vanilla: Option<&[u8]>) -> Result<Merged> {
    let mut broken = Vec::new();
    let mut docs: Vec<(usize, Map<String, Value>)> = Vec::new();
    let mut originals = Vec::new();
    for i in inputs {
        match lenient::parse(&i.bytes) {
            Ok(Value::Object(o)) => {
                docs.push((i.source, o));
                originals.push(i);
            }
            Ok(_) => broken.push((i.source, "it is not a JSON object".into())),
            Err(e) => broken.push((i.source, e.message)),
        }
    }
    if docs.is_empty() {
        let why = broken.first().map(|(_, m)| m.clone()).unwrap_or_default();
        return Err(Error::corrupt(format!("{path} is unreadable in every pack: {why}")));
    }
    let all: Vec<usize> = docs.iter().map(|(s, _)| *s).collect();
    let (value, used) = match kind {
        MergeKind::LangJson | MergeKind::Regional => (keys(docs), all),
        MergeKind::Sounds => (sounds(docs), all),
        MergeKind::Atlas => (atlas(docs), all),
        MergeKind::Font => (font(docs), all),
        MergeKind::Blockstates => blockstates(docs),
        MergeKind::ItemDefinition => {
            let vanilla = vanilla.and_then(|v| lenient::parse(v).ok());
            item_definitions(docs, path, vanilla.as_ref())
        }
        MergeKind::ItemOverrides => item_overrides(docs),
        MergeKind::Override | MergeKind::LangLines | MergeKind::Splashes => {
            return Err(Error::internal("Not a JSON merge"));
        }
    };
    // A file that ends up coming from one pack is copied, not rewritten.
    if let [only] = used.as_slice()
        && let Some(i) = originals.iter_mut().find(|i| i.source == *only)
    {
        return Ok(Merged { bytes: std::mem::take(&mut i.bytes), used, broken });
    }
    Ok(Merged { bytes: serde_json::to_vec(&value)?, used, broken })
}

/// Union of the keys. The top pack wins on the same key.
fn keys(docs: Vec<(usize, Map<String, Value>)>) -> Value {
    let mut out = Map::new();
    for (_, doc) in docs.into_iter().rev() {
        for (k, v) in doc {
            out.insert(k, v);
        }
    }
    Value::Object(out)
}

/// `key=value` lines, before 1.13.
fn lang_lines(inputs: Vec<Input>) -> Merged {
    // With this Forge directive the file has other escaping rules, so it cannot be mixed.
    let escaped = |i: &Input| lenient::decode(&i.bytes).trim_start().starts_with("#PARSE_ESCAPES");
    if inputs.iter().any(escaped) {
        let first = inputs.into_iter().next();
        return first.map(|i| Merged { bytes: i.bytes, used: vec![i.source], broken: vec![] }).unwrap_or_default();
    }
    let mut out = Map::new();
    for i in inputs.iter().rev() {
        for line in lenient::decode(&i.bytes).lines() {
            if let Some((k, v)) = line.split_once('=').filter(|_| !line.starts_with('#')) {
                out.insert(k.to_string(), v.into());
            }
        }
    }
    let mut text = String::new();
    for (k, v) in &out {
        text.push_str(&format!("{k}={}\n", v.as_str().unwrap_or_default()));
    }
    Merged { bytes: text.into_bytes(), used: inputs.iter().map(|i| i.source).collect(), broken: vec![] }
}

/// All lines of all packs, once each.
fn splashes(inputs: Vec<Input>) -> Merged {
    let mut seen = HashSet::new();
    let mut text = String::new();
    for i in &inputs {
        for line in lenient::decode(&i.bytes).lines().map(str::trim).filter(|l| !l.is_empty()) {
            if seen.insert(line.to_string()) {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    Merged { bytes: text.into_bytes(), used: inputs.iter().map(|i| i.source).collect(), broken: vec![] }
}

/// Events are added up from the bottom. `"replace": true` starts an event over, and must survive
/// in the result because the game's own sounds are still below. Without it the subtitle of the
/// lowest pack stays, which is what the game does.
fn sounds(docs: Vec<(usize, Map<String, Value>)>) -> Value {
    let mut out: Map<String, Value> = Map::new();
    for (_, doc) in docs.into_iter().rev() {
        for (event, def) in doc {
            let replace = def["replace"].as_bool().unwrap_or(false);
            match out.get_mut(&event).and_then(Value::as_object_mut) {
                Some(below) if !replace => {
                    let more = def.get("sounds").and_then(Value::as_array).cloned().unwrap_or_default();
                    match below.get_mut("sounds").and_then(Value::as_array_mut) {
                        Some(list) => list.extend(more),
                        None => {
                            below.insert("sounds".into(), more.into());
                        }
                    }
                }
                _ => {
                    out.insert(event, def);
                }
            }
        }
    }
    Value::Object(out)
}

/// Sources run from the bottom pack to the top one, and later ones win. A repeated source only
/// needs its last run.
fn atlas(docs: Vec<(usize, Map<String, Value>)>) -> Value {
    let all: Vec<Value> = docs.into_iter().rev().flat_map(|(_, d)| list(d, "sources")).collect();
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = HashSet::new();
    for v in all.into_iter().rev() {
        if seen.insert(v.to_string()) {
            kept.push(v);
        }
    }
    kept.reverse();
    json!({ "sources": kept })
}

/// Glyphs are looked up provider by provider, those of the top pack first.
fn font(docs: Vec<(usize, Map<String, Value>)>) -> Value {
    let mut seen = HashSet::new();
    let providers: Vec<Value> =
        docs.into_iter().flat_map(|(_, d)| list(d, "providers")).filter(|v| seen.insert(v.to_string())).collect();
    json!({ "providers": providers })
}

fn list(mut doc: Map<String, Value>, key: &str) -> Vec<Value> {
    match doc.remove(key) {
        Some(Value::Array(a)) => a,
        _ => vec![],
    }
}

/// The game applies each definition over the previous one, state by state. Variants of a lower
/// pack survive only for states that no higher pack describes. Overlapping variants in one file
/// are an error for the game, so they are dropped even when they cover more states.
fn blockstates(docs: Vec<(usize, Map<String, Value>)>) -> (Value, Vec<usize>) {
    let mut docs = docs.into_iter();
    let Some((top, mut out)) = docs.next() else { return (Value::Null, vec![]) };
    let mut used = vec![top];
    // Forge's own format nests differently, and a multipart covers every state.
    let mergeable = |d: &Map<String, Value>| !d.contains_key("forge_marker") && !d.contains_key("multipart");
    for (source, mut doc) in docs {
        if !mergeable(&out) {
            break;
        }
        let Some(Value::Object(lower)) = doc.remove("variants").filter(|_| mergeable(&doc)) else { break };
        let Some(upper) = out.get_mut("variants").and_then(Value::as_object_mut) else { break };
        let taken: Vec<Vec<(String, String)>> = upper.keys().map(|k| conditions(k)).collect();
        let mut added = false;
        for (key, model) in lower {
            let mine = conditions(&key);
            if !taken.iter().any(|t| overlap(t, &mine)) {
                upper.insert(key, model);
                added = true;
            }
        }
        if added {
            used.push(source);
        }
    }
    (Value::Object(out), used)
}

fn conditions(key: &str) -> Vec<(String, String)> {
    key.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect()
}

/// Two variants describe a common state unless they disagree on a property.
fn overlap(a: &[(String, String)], b: &[(String, String)]) -> bool {
    !a.iter().any(|(k, v)| b.iter().any(|(k2, v2)| k == k2 && v != v2))
}

/// Chain the definitions: where the higher pack falls back to the normal look of the item, the
/// lower pack decides.
fn item_definitions(
    docs: Vec<(usize, Map<String, Value>)>,
    path: &str,
    vanilla: Option<&Value>,
) -> (Value, Vec<usize>) {
    let mut docs = docs.into_iter();
    let Some((top, mut out)) = docs.next() else { return (Value::Null, vec![]) };
    let mut used = vec![top];
    let normal = Normal { ids: vanilla_ids(path), tree: vanilla.and_then(|v| v.get("model")) };
    for (source, doc) in docs {
        let (Some(upper), Some(lower)) = (out.get_mut("model"), doc.get("model")) else { continue };
        // A pack that restates the normal look adds nothing to the chain.
        if normal.is(lower) {
            continue;
        }
        if chain(upper, lower, &normal, true) {
            used.push(source);
        }
    }
    (Value::Object(out), used)
}

struct Normal<'a> {
    ids: [String; 2],
    tree: Option<&'a Value>,
}

impl Normal<'_> {
    fn is(&self, node: &Value) -> bool {
        if self.tree == Some(node) {
            return true;
        }
        let plain = kind_of(node) == "model" && node.get("tints").is_none();
        plain && node["model"].as_str().is_some_and(|m| self.ids.iter().any(|id| strip_ns(id) == strip_ns(m)))
    }
}

fn vanilla_ids(path: &str) -> [String; 2] {
    let (ns, rest) = crate::paths::split_asset(path).unwrap_or(("minecraft", path));
    let name = rest.trim_start_matches("items/").trim_end_matches(".json");
    [format!("{ns}:item/{name}"), format!("{ns}:block/{name}")]
}

fn strip_ns(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn kind_of(node: &Value) -> &str {
    strip_ns(node["type"].as_str().unwrap_or_default())
}

/// Put `lower` where `node` shows the normal look. True when something changed.
fn chain(node: &mut Value, lower: &Value, normal: &Normal<'_>, root: bool) -> bool {
    // The whole definition being the normal look is a choice of the top pack, so it is respected.
    if !root && normal.is(node) {
        *node = lower.clone();
        return true;
    }
    match kind_of(node) {
        "range_dispatch" => {
            // Two lists over the same number, usually custom_model_data, become one list.
            let same_field = |k: &&str| match (node[*k].as_str(), lower[*k].as_str()) {
                (Some(a), Some(b)) => strip_ns(a) == strip_ns(b),
                _ => node[*k] == lower[*k],
            };
            let fields =
                ["property", "index", "scale", "target", "source", "period", "remaining", "normalize", "wobble"];
            let same = kind_of(lower) == "range_dispatch" && fields.iter().all(same_field);
            let mut changed = false;
            if same
                && let (Some(mine), Some(theirs)) = (node["entries"].as_array().cloned(), lower["entries"].as_array())
            {
                let threshold = |e: &Value| e["threshold"].as_f64().unwrap_or(0.0);
                let mut all = mine.clone();
                all.extend(theirs.iter().filter(|t| !mine.iter().any(|m| threshold(m) == threshold(t))).cloned());
                changed = all.len() > mine.len();
                all.sort_by(|a, b| threshold(a).total_cmp(&threshold(b)));
                node["entries"] = all.into();
            }
            let below = if same { lower.get("fallback") } else { Some(lower) };
            below.is_some_and(|l| fallback(node, "fallback", l, normal)) || changed
        }
        "select" => fallback(node, "fallback", lower, normal),
        // Conditions such as "has this component" show the normal look when false.
        "condition" => fallback(node, "on_false", lower, normal),
        _ => false,
    }
}

fn fallback(node: &mut Value, key: &str, lower: &Value, normal: &Normal<'_>) -> bool {
    if normal.is(lower) {
        return false;
    }
    match node.get_mut(key) {
        Some(next) if !next.is_null() => chain(next, lower, normal, false),
        // Without a fallback the item would be invisible.
        _ if key == "fallback" => {
            node[key] = lower.clone();
            true
        }
        _ => false,
    }
}

/// Models chosen by `custom_model_data` in the `overrides` list. The game takes the last entry
/// whose number is not above the item's, so the combined list has to be sorted.
fn item_overrides(docs: Vec<(usize, Map<String, Value>)>) -> (Value, Vec<usize>) {
    let mut docs = docs.into_iter();
    let Some((top, mut out)) = docs.next() else { return (Value::Null, vec![]) };
    let mut used = vec![top];
    let number = |o: &Value| o["predicate"]["custom_model_data"].as_f64();
    let mut all: Vec<Value> = out.get("overrides").and_then(Value::as_array).cloned().unwrap_or_default();
    for (source, doc) in docs {
        let theirs = doc.get("overrides").and_then(Value::as_array).into_iter().flatten();
        let new: Vec<Value> = theirs
            .filter(|t| number(t).is_some() && !all.iter().any(|m| m["predicate"] == t["predicate"]))
            .cloned()
            .collect();
        if !new.is_empty() {
            all.extend(new);
            used.push(source);
        }
    }
    if used.len() > 1 {
        all.sort_by(|a, b| number(a).unwrap_or(0.0).total_cmp(&number(b).unwrap_or(0.0)));
        out.insert("overrides".into(), all.into());
    }
    (Value::Object(out), used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(kind: MergeKind, path: &str, docs: &[Value]) -> (Value, Vec<usize>) {
        let inputs =
            docs.iter().enumerate().map(|(source, d)| Input { source, bytes: d.to_string().into_bytes() }).collect();
        let m = merge(kind, path, inputs, None).unwrap();
        (serde_json::from_slice(&m.bytes).unwrap(), m.used)
    }

    #[test]
    fn languages_union_with_the_top_pack_winning() {
        let (v, used) = run(
            MergeKind::LangJson,
            "l",
            &[json!({"a": "top"}), json!({"a": "low", "b": "low"}), json!({"c": "lowest", "b": "x"})],
        );
        assert_eq!((v, used), (json!({"a": "top", "b": "low", "c": "lowest"}), vec![0, 1, 2]));

        let i = |source, s: &str| Input { source, bytes: s.as_bytes().to_vec() };
        let m =
            merge(MergeKind::LangLines, "l", vec![i(0, "a=1=1\r\n#x=y\n"), i(1, "a=2\nb=3\n\njunk\n")], None).unwrap();
        assert_eq!(String::from_utf8(m.bytes).unwrap(), "a=1=1\nb=3\n");
        let m = merge(MergeKind::LangLines, "l", vec![i(0, "a=1"), i(1, "#PARSE_ESCAPES\nb=3")], None).unwrap();
        assert_eq!((m.bytes, m.used), (b"a=1".to_vec(), vec![0]));
    }

    #[test]
    fn sounds_add_up_and_replace_starts_over() {
        let top = json!({"x": {"sounds": ["t"], "subtitle": "ignored"}, "y": {"replace": true, "sounds": ["t"], "subtitle": "s"}, "new": {"sounds": [{"name": "n"}]}});
        let low = json!({"x": {"sounds": ["l"], "subtitle": "kept"}, "y": {"sounds": ["l"]}, "z": {"replace": true, "sounds": ["l"]}});
        let (v, _) = run(MergeKind::Sounds, "s", &[top.clone(), low.clone()]);
        assert_eq!(v["x"], json!({"sounds": ["l", "t"], "subtitle": "kept"}));
        assert_eq!(
            v["y"],
            json!({"replace": true, "sounds": ["t"], "subtitle": "s"}),
            "still replaces the game's sounds"
        );
        assert_eq!(v["z"], json!({"replace": true, "sounds": ["l"]}));
        assert_eq!(v["new"], top["new"]);
        // Adding on top of an event that replaces keeps the replacement.
        let (v, _) = run(MergeKind::Sounds, "s", &[json!({"z": {"sounds": ["t"]}}), low]);
        assert_eq!(v["z"], json!({"replace": true, "sounds": ["l", "t"]}));
    }

    #[test]
    fn atlases_and_fonts_keep_their_order() {
        let s = |n: &str| json!({"type": "single", "resource": n});
        let filter = json!({"type": "filter", "pattern": {}});
        let (v, _) =
            run(MergeKind::Atlas, "a", &[json!({"sources": [filter, s("a")]}), json!({"sources": [s("a"), s("b")]})]);
        assert_eq!(
            v,
            json!({"sources": [s("b"), filter, s("a")]}),
            "bottom first, repeated entries keep their last run"
        );

        let p = |n: &str| json!({"type": "bitmap", "file": n});
        let (v, _) = run(
            MergeKind::Font,
            "f",
            &[json!({"providers": [p("t1"), p("t2")]}), json!({"providers": [p("l"), p("t1")]})],
        );
        assert_eq!(v, json!({"providers": [p("t1"), p("t2"), p("l")]}), "top first");
    }

    #[test]
    fn blockstates_fill_in_missing_states_only() {
        let v = |m: Value| json!({ "variants": m });
        let (r, used) = run(
            MergeKind::Blockstates,
            "b",
            &[v(json!({"facing=north": 1})), v(json!({"facing=north": 2, "facing=south": 3}))],
        );
        assert_eq!((r, used), (v(json!({"facing=north": 1, "facing=south": 3})), vec![0, 1]));
        // Same states written in another order, or with fewer properties, would clash.
        let (r, used) =
            run(MergeKind::Blockstates, "b", &[v(json!({"a=1,b=2": 1})), v(json!({"b=2,a=1": 2, "a=1": 3, "a=2": 4}))]);
        assert_eq!((r, used), (v(json!({"a=1,b=2": 1, "a=2": 4})), vec![0, 1]));
        for top in [v(json!({"": 1})), json!({"multipart": []}), json!({"forge_marker": 1, "variants": {}})] {
            assert_eq!(run(MergeKind::Blockstates, "b", &[top.clone(), v(json!({"a=1": 2}))]), (top, vec![0]));
        }
        assert_eq!(run(MergeKind::Blockstates, "b", &[v(json!({"a=1": 1})), json!({"multipart": []})]).1, [0]);
    }

    const SWORD: &str = "assets/minecraft/items/diamond_sword.json";

    fn model(id: &str) -> Value {
        json!({"type": "minecraft:model", "model": id})
    }

    #[test]
    fn item_definitions_chain_through_the_normal_look() {
        let select = |name: &str, fallback: Value| json!({"model": {"type": "select", "property": "component", "cases": [{"when": name, "model": model(name)}], "fallback": fallback}});
        let normal = model("minecraft:item/diamond_sword");
        let (v, used) =
            run(MergeKind::ItemDefinition, SWORD, &[select("a", normal.clone()), select("b", normal.clone())]);
        assert_eq!(used, [0, 1]);
        assert_eq!(v["model"]["fallback"], select("b", normal.clone())["model"]);
        // The top pack gives the item another look: nothing to chain.
        assert_eq!(
            run(MergeKind::ItemDefinition, SWORD, &[select("a", model("my:sword")), select("b", normal.clone())]).1,
            [0]
        );
        assert_eq!(
            run(MergeKind::ItemDefinition, SWORD, &[json!({"model": normal}), select("b", normal.clone())]).1,
            [0]
        );
        // A plain retexture below becomes the normal look.
        let (v, _) = run(
            MergeKind::ItemDefinition,
            SWORD,
            &[select("a", model("item/diamond_sword")), json!({"model": model("my:sword")})],
        );
        assert_eq!(v["model"]["fallback"], model("my:sword"));
    }

    #[test]
    fn item_definitions_join_number_lists() {
        let range = |n: &[(f64, &str)]| {
            let entries: Vec<Value> = n.iter().map(|(t, m)| json!({"threshold": t, "model": model(m)})).collect();
            json!({"model": {"type": "minecraft:range_dispatch", "property": "custom_model_data", "entries": entries, "fallback": model("item/diamond_sword")}})
        };
        let (v, used) = run(
            MergeKind::ItemDefinition,
            SWORD,
            &[range(&[(1.0, "a1"), (5.0, "a5")]), range(&[(3.0, "b3"), (5.0, "b5"), (100.0, "b100")])],
        );
        assert_eq!(used, [0, 1]);
        let got: Vec<_> =
            v["model"]["entries"].as_array().unwrap().iter().map(|e| e["model"]["model"].as_str().unwrap()).collect();
        assert_eq!(got, ["a1", "b3", "a5", "b100"]);
        assert_eq!(v["model"]["fallback"], model("item/diamond_sword"));
    }

    #[test]
    fn item_definitions_know_the_games_own_tree() {
        let bow = json!({"model": {"type": "condition", "property": "using_item", "on_false": model("item/bow"), "on_true": model("item/bow_pulling")}});
        let top = json!({"model": {"type": "select", "property": "p", "cases": [], "fallback": bow["model"]}});
        let low = json!({"model": {"type": "select", "property": "q", "cases": [1], "fallback": bow["model"]}});
        let inputs = [&top, &low]
            .iter()
            .enumerate()
            .map(|(source, d)| Input { source, bytes: d.to_string().into_bytes() })
            .collect();
        let m = merge(
            MergeKind::ItemDefinition,
            "assets/minecraft/items/bow.json",
            inputs,
            Some(bow.to_string().as_bytes()),
        )
        .unwrap();
        let v: Value = serde_json::from_slice(&m.bytes).unwrap();
        assert_eq!(v["model"]["fallback"], low["model"]);
    }

    #[test]
    fn model_overrides_are_sorted_by_number() {
        let o = |n: u32, m: &str| json!({"predicate": {"custom_model_data": n}, "model": m});
        let pull = json!({"predicate": {"pulling": 1}, "model": "p"});
        let top = json!({"parent": "item/generated", "textures": {"layer0": "top"}, "overrides": [pull, o(5, "t5")]});
        let low = json!({"parent": "item/handheld", "overrides": [{"predicate": {"pulling": 1, "pull": 0.5}, "model": "no"}, o(2, "l2"), o(5, "l5"), o(9, "l9")]});
        let (v, used) = run(MergeKind::ItemOverrides, "m", &[top.clone(), low]);
        assert_eq!(used, [0, 1]);
        assert_eq!(v["parent"], "item/generated");
        assert_eq!(v["overrides"], json!([pull, o(2, "l2"), o(5, "t5"), o(9, "l9")]));
        assert_eq!(run(MergeKind::ItemOverrides, "m", &[top.clone(), json!({"parent": "x"})]), (top, vec![0]));
    }

    #[test]
    fn broken_files_are_skipped_and_single_ones_copied() {
        let i = |source, s: &str| Input { source, bytes: s.as_bytes().to_vec() };
        let m = merge(MergeKind::LangJson, "l", vec![i(0, "{oops"), i(1, "{ \"a\":  1 }")], None).unwrap();
        assert_eq!((m.used, m.broken.len()), (vec![1], 1));
        assert_eq!(m.bytes, b"{ \"a\":  1 }", "untouched");
        assert!(merge(MergeKind::LangJson, "l", vec![i(0, "[]"), i(1, "x")], None).is_err());
        let m = merge(MergeKind::Splashes, "s", vec![i(0, "A\nB\n"), i(1, "B\r\n\nC")], None).unwrap();
        assert_eq!(m.bytes, b"A\nB\nC\n");
        let (v, _) = run(MergeKind::Regional, "r", &[json!({"KOR": [1]}), json!({"KOR": [2], "ESP": [3]})]);
        assert_eq!(v, json!({"KOR": [1], "ESP": [3]}));
    }
}
