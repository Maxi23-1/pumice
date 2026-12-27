//! Which mods patch the same game code.
//!
//! Mods change Minecraft by "mixing in" to its classes. Two mods that rewrite the same method are
//! the most common cause of crashes and odd behaviour, and nothing warns about it. This module
//! reads the mixins of every jar and reports the overlaps, worst first.

use crate::classfile::{self, Class, Element};
use crate::lenient;
use crate::modfile::{self, ModMeta};
use crate::ranges;
use crate::state::State;
use pumice_base::content::{ContentKind, ContentLock, DISABLED};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Seek};
use std::sync::atomic::{AtomicUsize, Ordering};
use zip::ZipArchive;

/// Bump to throw away cached results.
pub const PARSER_VERSION: i64 = 2;

/// How a mixin changes a method, from most to least invasive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatchKind {
    /// Replaces the whole method.
    Overwrite,
    /// Replaces one call or field access inside it. Only one mod can win.
    Redirect,
    /// Changes one value. Usually stacks.
    Modify,
    /// Wraps a call or the method. Designed to stack.
    Wrap,
    /// Adds code. Stacks.
    Inject,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    /// Class with dots, as the jar names it.
    pub target: String,
    pub method: String,
    pub descriptor: Option<String>,
    pub kind: PatchKind,
    /// The call a redirect replaces.
    pub at: Option<String>,
    pub mixin: String,
    pub priority: i32,
}

/// Mixins of one mod inside a jar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ModPatches {
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    /// Every class touched, also by mixins that only add members.
    pub targets: Vec<String>,
    pub patches: Vec<Patch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Both mods work on the class, in ways that normally stack.
    Low,
    /// One replaces code that another one hooks into.
    Medium,
    /// Two mods replace the same code: only one of them can win, or the game crashes.
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixinPatch {
    /// Id of the mod, a key of `MixinReport.mods`.
    pub mod_id: String,
    pub kind: PatchKind,
    /// Simple name of the mixin class, for bug reports.
    pub mixin: String,
    pub priority: i32,
    /// Call replaced by a redirect, when known.
    pub at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MethodOverlap {
    pub method: String,
    pub risk: Risk,
    pub patches: Vec<MixinPatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClassOverlap {
    /// Class name as the mods see it. Fabric mods before 26.1 use names such as `net.minecraft.class_310`.
    pub target: String,
    /// Readable name, for the classes everyone patches.
    pub label: String,
    pub risk: Risk,
    /// Ids of the mods that touch it.
    pub mods: Vec<String>,
    /// Methods touched by more than one mod, riskiest first.
    pub methods: Vec<MethodOverlap>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixinMod {
    pub id: String,
    pub name: String,
    /// File in the instance that brings it.
    pub path: String,
    /// Classes this mod patches.
    pub targets: u32,
    pub overwrites: u32,
    pub redirects: u32,
    pub injects: u32,
}

/// Two mods and how much they step on each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MixinPair {
    pub a: String,
    pub b: String,
    pub risk: Risk,
    /// Classes both touch.
    pub classes: u32,
    /// Methods both touch.
    pub methods: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixinReport {
    pub mods: Vec<MixinMod>,
    /// Riskiest first, then by number of mods involved.
    pub overlaps: Vec<ClassOverlap>,
    pub pairs: Vec<MixinPair>,
    /// Files that could not be read, with the reason.
    pub skipped: Vec<String>,
    pub elapsed_ms: u64,
}

// ---------------------------------------------------------------- reading jars

/// All mixins of a jar and of the jars inside it.
pub fn read_jar(path: &Path) -> Result<Vec<ModPatches>> {
    let info = modfile::inspect(path)?;
    let mut zip = zipx::open(path)?;
    let mut out = read_zip(&mut zip, &info.mods);
    // Direct children only by path; deeper ones are reached through their parent.
    let mut open: HashMap<String, ZipArchive<Cursor<Vec<u8>>>> = HashMap::new();
    for n in &info.nested {
        let archive = match n.path.rsplit_once("!/") {
            Some((parent, name)) => open.get_mut(parent).and_then(|p| zipx::read_entry(p, name).ok().flatten()),
            None => zipx::read_entry(&mut zip, &n.path).ok().flatten(),
        };
        if let Some(mut z) = archive.and_then(|b| ZipArchive::new(Cursor::new(b)).ok()) {
            out.extend(read_zip(&mut z, &n.mods));
            open.insert(n.path.clone(), z);
        }
    }
    Ok(out)
}

fn read_zip<R: Read + Seek>(zip: &mut ZipArchive<R>, mods: &[ModMeta]) -> Vec<ModPatches> {
    let mut out: Vec<ModPatches> = Vec::new();
    let mut cache: HashMap<String, Vec<(String, Vec<Patch>)>> = HashMap::new();
    let mut done: Vec<(&str, &str)> = Vec::new();
    for m in mods {
        let mut p = ModPatches {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            loader: m.loader.clone(),
            ..Default::default()
        };
        for config in &m.mixin_configs {
            // Several mods in one jar share the list; count each config once per loader.
            if done.contains(&(m.loader.as_str(), config.as_str())) {
                continue;
            }
            done.push((&m.loader, config));
            let found = cache.entry(config.clone()).or_insert_with(|| read_config(zip, config));
            for (target, patches) in found {
                p.targets.push(target.clone());
                p.patches.extend(patches.iter().cloned());
            }
        }
        p.targets.sort();
        p.targets.dedup();
        out.push(p);
    }
    out
}

/// `(target, patches)` for every mixin class of a config file.
fn read_config<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Vec<(String, Vec<Patch>)> {
    let Some(v) = zipx::read_entry(zip, name).ok().flatten().and_then(|b| lenient::json(&b).ok()) else { return vec![] };
    let package = v["package"].as_str().unwrap_or_default().replace('.', "/");
    // `priority` is something else: the order of the files.
    let priority = v["mixinPriority"].as_i64().unwrap_or(1000) as i32;
    let refmap = v["refmap"]
        .as_str()
        .and_then(|r| zipx::read_entry(zip, r).ok().flatten())
        .and_then(|b| lenient::json(&b).ok())
        .unwrap_or(Value::Null);
    let mut out = Vec::new();
    for class in ["mixins", "client", "server"].iter().flat_map(|k| v[k].as_array().into_iter().flatten()) {
        let Some(class) = class.as_str() else { continue };
        let path = if package.is_empty() { class.replace('.', "/") } else { format!("{package}/{}", class.replace('.', "/")) };
        let Some(bytes) = zipx::read_entry(zip, &format!("{path}.class")).ok().flatten() else { continue };
        if let Some(c) = classfile::parse(&bytes) {
            out.extend(patches_of(&c, &refmap["mappings"][&path], priority));
        }
    }
    out
}

const MIXIN: &str = "Lorg/spongepowered/asm/mixin/Mixin;";

fn patch_kind(annotation: &str) -> Option<PatchKind> {
    let name = annotation.rsplit('/').next()?.trim_end_matches(';');
    let known = annotation.starts_with("Lorg/spongepowered/asm/mixin/") || annotation.contains("/mixinextras/");
    if !known {
        return None;
    }
    Some(match name {
        "Overwrite" => PatchKind::Overwrite,
        "Redirect" => PatchKind::Redirect,
        "Inject" => PatchKind::Inject,
        "ModifyArg"
        | "ModifyArgs"
        | "ModifyVariable"
        | "ModifyConstant"
        | "ModifyExpressionValue"
        | "ModifyReturnValue"
        | "ModifyReceiver" => PatchKind::Modify,
        "WrapOperation" | "WrapWithCondition" | "WrapMethod" => PatchKind::Wrap,
        _ => return None,
    })
}

/// `refmap` translates the names in annotations into the ones the running game uses.
fn patches_of(c: &Class, refmap: &Value, default_priority: i32) -> Vec<(String, Vec<Patch>)> {
    let Some(mixin) = c.annotations.iter().find(|a| a.kind == MIXIN) else { return vec![] };
    let real = |s: &str| refmap[s].as_str().unwrap_or(s).to_string();
    let mut targets: Vec<String> = Vec::new();
    for e in mixin.get("value").map(Element::items).unwrap_or_default() {
        if let Element::Class(d) = e {
            targets.push(dotted(d));
        }
    }
    for e in mixin.get("targets").map(Element::items).unwrap_or_default() {
        if let Some(t) = e.text() {
            targets.push(dotted(&real(t)));
        }
    }
    let priority = match mixin.get("priority") {
        Some(Element::Int(n)) => *n,
        _ => default_priority,
    };
    let simple = c.name.rsplit('/').next().unwrap_or(&c.name).to_string();

    // (method, descriptor, kind, at)
    let mut found: Vec<(String, Option<String>, PatchKind, Option<String>)> = Vec::new();
    for m in &c.methods {
        for a in &m.annotations {
            let Some(kind) = patch_kind(&a.kind) else { continue };
            if kind == PatchKind::Overwrite {
                found.push((m.name.clone(), Some(m.descriptor.clone()), kind, None));
                continue;
            }
            let at = a.get("at").and_then(|e| at_target(e.items().first()?)).map(|t| real(&t));
            for e in a.get("method").map(Element::items).unwrap_or_default() {
                if let Some(s) = e.text() {
                    let (name, desc) = method_ref(&real(s));
                    found.push((name, desc, kind, at.clone()));
                }
            }
        }
    }
    targets
        .into_iter()
        .map(|t| {
            let list = found.iter().map(|(method, descriptor, kind, at)| Patch {
                target: t.clone(),
                method: method.clone(),
                descriptor: descriptor.clone(),
                kind: *kind,
                at: at.clone(),
                mixin: simple.clone(),
                priority,
            });
            (t.clone(), list.collect())
        })
        .collect()
}

fn at_target(e: &Element) -> Option<String> {
    let Element::Annotation(a) = e else { return None };
    a.get("target").and_then(Element::text).map(str::to_string)
}

/// `Lnet/minecraft/class_310;` or `net/minecraft/class_310` to dots.
fn dotted(s: &str) -> String {
    s.strip_prefix('L').and_then(|s| s.strip_suffix(';')).unwrap_or(s).replace('/', ".")
}

/// `Lowner;name(args)ret`, `name(args)ret` or `name`, optionally with a `*` quantifier.
fn method_ref(s: &str) -> (String, Option<String>) {
    let s = s.trim();
    let (head, desc) = match s.find('(') {
        Some(i) => (&s[..i], Some(s[i..].to_string())),
        None => (s, None),
    };
    let name = head.rsplit([';', '.']).next().unwrap_or(head);
    let name = name.split(['{', '+']).next().unwrap_or(name).trim();
    let name = if name.len() > 1 { name.trim_end_matches('*') } else { name };
    (name.to_string(), desc)
}

// ---------------------------------------------------------------- comparing mods

/// One mod as loaded by the game.
struct Owner<'a> {
    patches: &'a ModPatches,
    path: &'a str,
}

/// Find the overlaps. `files` holds `(path in the instance, mixins)`.
pub fn compare(files: &[(String, Arc<Vec<ModPatches>>)], loader: Option<&str>) -> (Vec<MixinMod>, Vec<ClassOverlap>, Vec<MixinPair>) {
    // Libraries are bundled by many mods; the game loads only the newest copy.
    let mut owners: BTreeMap<&str, Owner> = BTreeMap::new();
    for (path, list) in files {
        let accepted = loader.map(modfile::accepts).unwrap_or_default();
        // A mod with metadata for two loaders is seen once, through the loader's first choice.
        let best = |id: &str| accepted.iter().find(|a| list.iter().any(|m| m.id == id && m.loader == **a));
        for m in list.iter() {
            if m.targets.is_empty() || best(&m.id).is_some_and(|b| *b != m.loader) {
                continue;
            }
            let newer = owners.get(m.id.as_str()).is_none_or(|o| ranges::cmp_any(&o.patches.version, &m.version).is_lt());
            if newer {
                owners.insert(&m.id, Owner { patches: m, path });
            }
        }
    }

    let count = |m: &ModPatches, f: &dyn Fn(PatchKind) -> bool| m.patches.iter().filter(|p| f(p.kind)).count() as u32;
    let mods: Vec<MixinMod> = owners
        .iter()
        .map(|(id, o)| MixinMod {
            id: id.to_string(),
            name: o.patches.name.clone(),
            path: o.path.to_string(),
            targets: o.patches.targets.len() as u32,
            overwrites: count(o.patches, &|k| k == PatchKind::Overwrite),
            redirects: count(o.patches, &|k| k == PatchKind::Redirect),
            injects: count(o.patches, &|k| k > PatchKind::Redirect),
        })
        .collect();

    let mut classes: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut methods: BTreeMap<&str, Vec<(&str, &Patch)>> = BTreeMap::new();
    for (id, o) in &owners {
        for t in &o.patches.targets {
            classes.entry(t).or_default().push(id);
        }
        for p in &o.patches.patches {
            methods.entry(&p.target).or_default().push((id, p));
        }
    }
    let same_file = |a: &str, b: &str| owners[a].path == owners[b].path;
    let mut pairs: BTreeMap<(&str, &str), (Risk, u32, u32)> = BTreeMap::new();
    let mut overlaps = Vec::new();
    for (target, ids) in &classes {
        let foreign = |id: &str| ids.iter().any(|o| *o != id && !same_file(o, id));
        let ids: Vec<&str> = ids.iter().copied().filter(|i| foreign(i)).collect();
        if ids.len() < 2 {
            continue;
        }
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                if !same_file(a, b) {
                    pairs.entry((a, b)).or_insert((Risk::Low, 0, 0)).1 += 1;
                }
            }
        }
        let list = group(methods.get(target).map(Vec::as_slice).unwrap_or_default());
        let mut out: Vec<MethodOverlap> = Vec::new();
        for (name, patches) in list {
            let mut worst: Option<Risk> = None;
            let mut seen: Vec<(&str, &str)> = Vec::new();
            for (i, (a, x)) in patches.iter().enumerate() {
                for (b, y) in &patches[i + 1..] {
                    if a == b || same_file(a, b) {
                        continue;
                    }
                    let risk = clash(x, y);
                    worst = worst.max(Some(risk));
                    let key = if a < b { (*a, *b) } else { (*b, *a) };
                    let e = pairs.entry(key).or_insert((Risk::Low, 0, 0));
                    e.0 = e.0.max(risk);
                    if !seen.contains(&key) {
                        seen.push(key);
                        e.2 += 1;
                    }
                }
            }
            let Some(risk) = worst else { continue };
            out.push(MethodOverlap {
                method: name,
                risk,
                patches: patches
                    .iter()
                    .map(|(id, p)| MixinPatch {
                        mod_id: id.to_string(),
                        kind: p.kind,
                        mixin: p.mixin.clone(),
                        priority: p.priority,
                        at: p.at.clone(),
                    })
                    .collect(),
            });
        }
        out.sort_by(|a, b| b.risk.cmp(&a.risk).then(b.patches.len().cmp(&a.patches.len())).then(a.method.cmp(&b.method)));
        overlaps.push(ClassOverlap {
            target: target.to_string(),
            label: label(target),
            risk: out.iter().map(|m| m.risk).max().unwrap_or(Risk::Low),
            mods: ids.iter().map(|s| s.to_string()).collect(),
            methods: out,
        });
    }
    overlaps.sort_by(|a, b| {
        b.risk.cmp(&a.risk).then(b.methods.len().cmp(&a.methods.len())).then(b.mods.len().cmp(&a.mods.len())).then(a.target.cmp(&b.target))
    });
    let mut pairs: Vec<MixinPair> = pairs
        .into_iter()
        .map(|((a, b), (risk, classes, methods))| MixinPair { a: a.into(), b: b.into(), risk, classes, methods })
        .collect();
    pairs.sort_by(|x, y| y.risk.cmp(&x.risk).then(y.methods.cmp(&x.methods)).then(y.classes.cmp(&x.classes)));
    (mods, overlaps, pairs)
}

/// Group by method. References without a descriptor join every overload of that name, because
/// that is what they match in the game too.
fn group<'a>(patches: &[(&'a str, &'a Patch)]) -> Vec<(String, Vec<(&'a str, &'a Patch)>)> {
    let mut by_name: BTreeMap<&str, Vec<(&str, &Patch)>> = BTreeMap::new();
    for (id, p) in patches {
        by_name.entry(&p.method).or_default().push((id, p));
    }
    let mut out = Vec::new();
    for (name, list) in by_name {
        let mut descriptors: Vec<&str> = list.iter().filter_map(|(_, p)| p.descriptor.as_deref()).collect();
        descriptors.sort_unstable();
        descriptors.dedup();
        if descriptors.len() < 2 {
            let shown = descriptors.first().map(|d| format!("{name}{d}")).unwrap_or_else(|| name.to_string());
            out.push((shown, list));
            continue;
        }
        for d in descriptors {
            let same = list.iter().filter(|(_, p)| p.descriptor.as_deref().is_none_or(|x| x == d)).copied().collect();
            out.push((format!("{name}{d}"), same));
        }
    }
    out
}

fn clash(a: &Patch, b: &Patch) -> Risk {
    use PatchKind::*;
    match (a.kind.min(b.kind), a.kind.max(b.kind)) {
        (Overwrite, Overwrite) => Risk::High,
        // The injection point may not exist any more in the replaced method.
        (Overwrite, _) => Risk::Medium,
        (Redirect, Redirect) => match (&a.at, &b.at) {
            // Different calls inside the same method can both be replaced.
            (Some(x), Some(y)) if x != y => Risk::Low,
            _ => Risk::High,
        },
        // Mixin keeps track of a replaced call, so that others can still wrap it or hook in next to it.
        _ => Risk::Low,
    }
}

/// Intermediary names of the classes that most mods patch, in Mojang's naming.
const NAMES: &[(&str, &str)] = &[
    ("class_310", "Minecraft"),
    ("class_757", "GameRenderer"),
    ("class_761", "LevelRenderer"),
    ("class_1297", "Entity"),
    ("class_1309", "LivingEntity"),
    ("class_1308", "Mob"),
    ("class_1657", "Player"),
    ("class_746", "LocalPlayer"),
    ("class_3222", "ServerPlayer"),
    ("class_1937", "Level"),
    ("class_3218", "ServerLevel"),
    ("class_638", "ClientLevel"),
    ("class_329", "Gui"),
    ("class_437", "Screen"),
    ("class_442", "TitleScreen"),
    ("class_332", "GuiGraphics"),
    ("class_327", "Font"),
    ("class_1792", "Item"),
    ("class_1799", "ItemStack"),
    ("class_2248", "Block"),
    ("class_2818", "LevelChunk"),
    ("class_634", "ClientPacketListener"),
    ("class_3244", "ServerGamePacketListenerImpl"),
    ("class_898", "EntityRenderDispatcher"),
    ("class_3898", "ChunkMap"),
    ("class_3215", "ServerChunkCache"),
    ("class_276", "RenderTarget"),
    ("class_4184", "Camera"),
    ("class_312", "MouseHandler"),
    ("class_309", "KeyboardHandler"),
    ("class_315", "Options"),
    ("class_1041", "Window"),
    ("class_702", "ParticleEngine"),
    ("class_2246", "Blocks"),
    ("class_1802", "Items"),
    ("class_1299", "EntityType"),
    ("class_4970", "BlockBehaviour"),
    ("class_1060", "TextureManager"),
    ("class_1059", "TextureAtlas"),
    ("class_1092", "ModelManager"),
    ("class_1144", "SoundManager"),
    ("class_918", "ItemRenderer"),
    ("class_776", "BlockRenderDispatcher"),
];

pub(crate) fn label(target: &str) -> String {
    let simple = target.rsplit('.').next().unwrap_or(target);
    let (outer, inner) = simple.split_once('$').unwrap_or((simple, ""));
    match NAMES.iter().find(|(k, _)| *k == outer) {
        Some((_, n)) if inner.is_empty() => n.to_string(),
        Some((_, n)) => format!("{n}${inner}"),
        None => simple.to_string(),
    }
}

// ---------------------------------------------------------------- method

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixinsParams {
    pub instance: String,
    /// Only overlaps at least this risky.
    #[serde(default)]
    pub min_risk: Option<Risk>,
    /// Only overlaps that involve this mod id.
    #[serde(default)]
    pub mod_id: Option<String>,
}

/// Read what is not cached with a bounded number of threads, then compare.
pub async fn report(ctx: &Ctx, p: MixinsParams) -> Result<MixinReport> {
    let start = std::time::Instant::now();
    let inst = ctx.instances.find(&p.instance)?;
    let lock = crate::scan::scan(ctx, &inst.id).await?;
    let c = ctx.clone();
    let (id, loader) = (inst.id.clone(), inst.loader.as_ref().map(|l| l.kind.as_str()));
    let (files, skipped) = fsx::blocking(move || collect(&c, &id, &lock)).await?;
    let (mods, mut overlaps, mut pairs) = compare(&files, loader);
    if let Some(min) = p.min_risk {
        overlaps.retain(|o| o.risk >= min);
        pairs.retain(|o| o.risk >= min);
    }
    if let Some(id) = &p.mod_id {
        overlaps.retain(|o| o.mods.contains(id));
        pairs.retain(|o| o.a == *id || o.b == *id);
    }
    Ok(MixinReport { mods, overlaps, pairs, skipped, elapsed_ms: start.elapsed().as_millis() as u64 })
}

type Files = Vec<(String, Arc<Vec<ModPatches>>)>;

fn collect(ctx: &Ctx, instance: &str, lock: &ContentLock) -> Result<(Files, Vec<String>)> {
    let state = ctx.ext::<State>();
    state.ready(ctx)?;
    let game = ctx.paths.game_dir(instance);
    let jobs: Vec<_> = lock
        .entries
        .iter()
        // Switched-off mods do not patch anything.
        .filter(|e| e.kind == ContentKind::Mod && e.enabled && !e.sha1.is_empty())
        .map(|e| (e.path.clone(), e.sha1.clone()))
        .collect();
    let mut found = state.mixins(ctx, jobs.iter().map(|(_, s)| s.as_str()))?;
    let todo: Vec<_> = jobs.iter().filter(|(_, s)| !found.contains_key(s)).collect();
    let mut skipped = Vec::new();
    if !todo.is_empty() {
        let next = AtomicUsize::new(0);
        // Unzipping is limited by the disk as much as by the CPU: more than eight threads only
        // makes the rest of the launcher stutter.
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(todo.len());
        let results = parking_lot::Mutex::new(Vec::with_capacity(todo.len()));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while let Some((path, sha1)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let r = read_jar(&file_on_disk(&game, path));
                        results.lock().push((path, sha1, r));
                    }
                });
            }
        });
        let mut fresh = Vec::new();
        for (path, sha1, r) in results.into_inner() {
            match r {
                Ok(v) => {
                    let v = Arc::new(v);
                    found.insert(sha1.clone(), v.clone());
                    fresh.push((sha1.clone(), v));
                }
                Err(e) => skipped.push(format!("{path}: {e}")),
            }
        }
        state.put_mixins(ctx, &fresh)?;
    }
    Ok((jobs.iter().filter_map(|(p, s)| Some((p.clone(), found.get(s)?.clone()))).collect(), skipped))
}

/// Where an entry really is, whether it is switched on or off.
pub fn file_on_disk(game: &Path, path: &str) -> PathBuf {
    let on = game.join(path);
    if on.exists() { on } else { game.join(format!("{path}{DISABLED}")) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::classfile::Method;
    use crate::classfile::tests::{Asm, ann};
    use crate::modfile::tests::jar;

    const INJ: &str = "Lorg/spongepowered/asm/mixin/injection/";

    pub fn mixin_class(name: &str, target: &str, methods: Vec<Method>) -> Vec<u8> {
        Asm::default().build(&Class {
            name: name.into(),
            annotations: vec![ann(MIXIN, &[("value", Element::Array(vec![Element::Class(target.into())]))])],
            methods,
        })
    }

    fn hook(kind: &str, method: &str, at: Option<&str>) -> Method {
        let mut values = vec![("method", Element::Array(vec![Element::Text(method.into())]))];
        if let Some(t) = at {
            values.push(("at", Element::Annotation(ann("Lx/At;", &[("target", Element::Text(t.into()))]))));
        }
        Method {
            name: format!("h_{method}").replace(['(', ')'], ""),
            descriptor: "()V".into(),
            annotations: vec![ann(&format!("{INJ}{kind};"), &values)],
        }
    }

    fn overwrite(name: &str) -> Method {
        Method { name: name.into(), descriptor: "()V".into(), annotations: vec![ann("Lorg/spongepowered/asm/mixin/Overwrite;", &[])] }
    }

    pub fn mod_jar(path: &Path, id: &str, class: &[u8], refmap: Option<&str>) {
        let meta = format!(r#"{{"schemaVersion":1,"id":"{id}","version":"1.0","mixins":["{id}.json"]}}"#);
        let cfg = format!(r#"{{"package":"{id}.mixin","mixins":["X"],"refmap":"{id}.refmap.json"}}"#);
        let class_path = format!("{id}/mixin/X.class");
        let mut files: Vec<(&str, &[u8])> = vec![("fabric.mod.json", meta.as_bytes()), (class_path.as_str(), class)];
        let cfg_name = format!("{id}.json");
        files.push((&cfg_name, cfg.as_bytes()));
        let map_name = format!("{id}.refmap.json");
        if let Some(r) = refmap {
            files.push((&map_name, r.as_bytes()));
        }
        jar(path, &files);
    }

    #[test]
    fn ranks_overlaps() {
        let dir = tempfile::tempdir().unwrap();
        let mc = "Lnet/minecraft/class_310;";
        let p = |n: &str| dir.path().join(n);
        mod_jar(
            &p("a.jar"),
            "a",
            &mixin_class(
                "a/mixin/X",
                mc,
                vec![overwrite("method_1"), hook("Inject", "tick", None), hook("Redirect", "render", Some("foo()V"))],
            ),
            Some(r#"{"mappings":{"a/mixin/X":{"tick":"Lnet/minecraft/class_310;method_2()V"}}}"#),
        );
        mod_jar(
            &p("b.jar"),
            "b",
            &mixin_class(
                "b/mixin/X",
                mc,
                vec![overwrite("method_1"), hook("Inject", "method_2()V", None), hook("Redirect", "render", Some("bar()V"))],
            ),
            None,
        );
        mod_jar(&p("c.jar"), "c", &mixin_class("c/mixin/X", mc, vec![hook("Inject", "method_1", None)]), None);
        mod_jar(&p("d.jar"), "d", &mixin_class("d/mixin/X", "Lother/Thing;", vec![overwrite("z")]), None);
        let files: Vec<_> =
            ["a", "b", "c", "d"].iter().map(|n| (format!("mods/{n}.jar"), Arc::new(read_jar(&p(&format!("{n}.jar"))).unwrap()))).collect();

        let (mods, overlaps, pairs) = compare(&files, Some("fabric"));
        assert_eq!(mods.len(), 4);
        assert_eq!(overlaps.len(), 1, "a class patched by one mod is not an overlap");
        let o = &overlaps[0];
        assert_eq!((o.label.as_str(), o.risk, o.mods.len()), ("Minecraft", Risk::High, 3));
        let m: Vec<_> = o.methods.iter().map(|m| (m.method.as_str(), m.risk, m.patches.len())).collect();
        assert_eq!(m, [("method_1()V", Risk::High, 3), ("method_2()V", Risk::Low, 2), ("render", Risk::Low, 2)]);
        assert_eq!((pairs[0].a.as_str(), pairs[0].b.as_str(), pairs[0].risk, pairs[0].methods), ("a", "b", Risk::High, 3));
        assert_eq!(pairs[1].risk, Risk::Medium);
    }

    #[test]
    fn overloads_are_kept_apart() {
        let p = |d: Option<&str>, k| Patch {
            target: "T".into(),
            method: "m".into(),
            descriptor: d.map(Into::into),
            kind: k,
            at: None,
            mixin: "X".into(),
            priority: 1000,
        };
        let (a, b, c) = (p(Some("(I)V"), PatchKind::Overwrite), p(Some("(F)V"), PatchKind::Overwrite), p(None, PatchKind::Inject));
        let g = group(&[("a", &a), ("b", &b), ("c", &c)]);
        assert_eq!(g.len(), 2);
        assert!(g.iter().all(|(_, l)| l.len() == 2));
    }

    #[test]
    fn reads_references() {
        assert_eq!(method_ref("Lnet/minecraft/A;tick(ZF)V"), ("tick".into(), Some("(ZF)V".into())));
        assert_eq!(method_ref("tick"), ("tick".into(), None));
        assert_eq!(method_ref("<init>*"), ("<init>".into(), None));
        assert_eq!(method_ref("*").0, "*");
    }
}
