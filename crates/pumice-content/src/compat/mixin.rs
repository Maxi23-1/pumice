//! What a mixin asks of the class it changes, and whether the class has it.
//!
//! The rules follow the source of Mixin 0.8.7 and Fabric's 0.17: `InjectionInfo`, `TargetSelectors`,
//! `RedirectInjector`, `MixinApplicatorStandard` and `MixinPreProcessorStandard`.

use super::codec::{Key, key, member, record};
use crate::classfile::{ACC_STATIC, Annotation, Element, Full, MemberRef, Op, RefKind, Value as Constant};
use crate::lenient;
use pumice_base::prelude::*;

record! {
    /// One mixin configuration file.
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Config {
        pub name: String,
        /// Decides in code which mixins apply, so nothing about them is certain.
        pub plugin: Option<String>,
        /// A mixin that cannot be applied stops the game. Otherwise it is only left out.
        pub required: bool,
        /// Only used under conditions the file states.
        pub conditional: bool,
        /// Not used by the client.
        pub server_only: bool,
        /// Loaders whose metadata names it, as [`super::read::FABRIC`] and [`super::read::FORGE`].
        pub flavours: u8,
        /// Classes the file lists and the jar does not have.
        pub absent: Vec<String>,
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Mixin {
        pub class: u32,
        pub config: u32,
        /// Only for a dedicated server.
        pub server_only: bool,
        /// Internal names of the classes it changes.
        pub targets: Vec<String>,
        pub priority: i32,
        /// The mod expects that the target may be missing.
        pub pseudo: bool,
        /// Has a marker of some other library that may switch it off.
        pub conditional: bool,
        /// Interfaces it adds by another way than `implements`.
        pub adds: Vec<String>,
        pub hooks: Vec<Hook>,
        pub needs: Vec<Need>,
        pub overwrites: Vec<Overwrite>,
    }
}

/// How a hook changes the code.
pub mod kind {
    pub const INJECT: u8 = 0;
    pub const REDIRECT: u8 = 1;
    pub const CONSTANT: u8 = 2;
    pub const MODIFY: u8 = 3;
    pub const WRAP: u8 = 4;
}

record! {
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Hook {
        pub kind: u8,
        /// The method in the mixin.
        pub handler: String,
        pub methods: Vec<Selector>,
        pub points: Vec<Point>,
        /// How many places it must find. Finding fewer stops the game.
        pub require: i32,
        /// It can end the method early.
        pub cancellable: bool,
        /// Uses something this reader does not know, so nothing is concluded from it.
        pub odd: bool,
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Selector {
        pub owner: Option<String>,
        pub name: Option<String>,
        pub desc: Option<String>,
        /// Written in a way that this reader does not follow, such as a regular expression.
        pub odd: bool,
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Point {
        /// `HEAD`, `INVOKE`, `RETURN`...
        pub at: String,
        pub target: Option<Selector>,
        pub ordinal: i32,
        pub opcode: i32,
        /// Only part of the method is searched.
        pub sliced: bool,
        /// For constants: which one, as [`Insn::a`] and [`Insn::b`].
        pub constant: Option<Insn>,
    }
}

record! {
    /// Something of the target that the mixin uses.
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Need {
        pub field: bool,
        /// Any of these names will do.
        pub names: Vec<String>,
        pub desc: Option<String>,
        /// Made with `@Accessor` or `@Invoker`.
        pub accessor: bool,
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct Overwrite {
        pub name: String,
        pub desc: String,
        /// The code that takes the place of the original.
        pub body: Vec<Insn>,
    }
}

record! {
    /// An instruction others can hook into, with shortened hashes: they are only compared inside one method.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct Insn {
        /// One of [`insn`].
        pub op: u8,
        pub a: u32,
        pub b: u32,
        pub c: u32,
    }
}

pub mod insn {
    pub const INVOKE: u8 = 1;
    pub const GET: u8 = 2;
    pub const PUT: u8 = 3;
    pub const NEW: u8 = 4;
    pub const CONST: u8 = 5;
    pub const GET_STATIC: u8 = 6;
    pub const PUT_STATIC: u8 = 7;
}

pub fn short(k: Key) -> u32 {
    (k >> 16) as u32
}

/// Turns the names in the code of a class into the ones the running game uses.
pub trait Names {
    fn class(&self, name: &str) -> Key;
    fn member(&self, m: &MemberRef) -> (Key, Key);
}

/// The code already has the right names.
pub struct SameNames;

impl Names for SameNames {
    fn class(&self, name: &str) -> Key {
        key(name)
    }
    fn member(&self, m: &MemberRef) -> (Key, Key) {
        (key(m.name), key(m.desc))
    }
}

/// The instruction in its short form, when others can hook into it.
pub fn insn_of(op: &Op, names: &dyn Names) -> Option<Insn> {
    let of = |code: u8, m: &MemberRef| {
        let (n, d) = names.member(m);
        Insn { op: code, a: short(names.class(m.owner)), b: short(n), c: short(d) }
    };
    Some(match op {
        Op::Invoke(m, _) => of(insn::INVOKE, m),
        Op::Field(m, 0xb2) => of(insn::GET_STATIC, m),
        Op::Field(m, 0xb3) => of(insn::PUT_STATIC, m),
        Op::Field(m, 0xb4) => of(insn::GET, m),
        Op::Field(m, _) => of(insn::PUT, m),
        Op::New(t) => Insn { op: insn::NEW, a: short(names.class(t)), b: 0, c: 0 },
        Op::Const(v) => constant(v),
        _ => return None,
    })
}

fn constant(v: &Constant) -> Insn {
    let (kind, bits) = match v {
        Constant::Int(i) => (1, *i as u32 as u64),
        Constant::Float(f) => (2, *f as u64),
        Constant::Long(l) => (3, *l),
        Constant::Double(d) => (4, *d),
        Constant::Text(s) => (5, key(s)),
        Constant::Null => (6, 0),
    };
    Insn { op: insn::CONST, a: kind, b: bits as u32, c: (bits >> 32) as u32 }
}

pub fn body(class: &Full, method: &crate::classfile::Member, names: &dyn Names) -> Vec<Insn> {
    let mut out = vec![];
    if let Some(code) = &method.code {
        class.walk(code, |_, op| out.extend(insn_of(&op, names)));
    }
    out
}

// ---------------------------------------------------------------- reading

pub const MIXIN: &str = "Lorg/spongepowered/asm/mixin/Mixin;";
const PACKAGE: &str = "Lorg/spongepowered/asm/mixin/";

/// A configuration together with what is only needed while its classes are read.
pub struct Setup {
    pub config: Config,
    pub refmap: Value,
    pub priority: i32,
    pub require: i32,
    /// `(internal class name, only for the server)`
    pub classes: Vec<(String, bool)>,
}

/// `file` reads another file of the same jar.
pub fn setup(name: &str, file: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<Setup> {
    let v = file(name).and_then(|b| lenient::json(&b).ok())?;
    // A few mods keep common values in a file that others name as their parent.
    let parent = v["parent"].as_str().and_then(&mut *file).and_then(|b| lenient::json(&b).ok()).unwrap_or(Value::Null);
    let of = |k: &str| if v[k].is_null() { parent[k].clone() } else { v[k].clone() };
    let package = of("package").as_str().unwrap_or_default().trim_end_matches('.').replace('.', "/");
    let mut classes = vec![];
    for (list, server) in [("mixins", false), ("client", false), ("server", true)] {
        for c in v[list].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let c = c.replace('.', "/");
            classes.push((if package.is_empty() { c } else { format!("{package}/{c}") }, server));
        }
    }
    let refmap = of("refmap").as_str().and_then(&mut *file).and_then(|b| lenient::json(&b).ok()).unwrap_or(Value::Null);
    let injectors = of("injectors");
    Some(Setup {
        priority: of("mixinPriority").as_i64().unwrap_or(1000) as i32,
        require: injectors["defaultRequire"].as_i64().unwrap_or(0) as i32,
        config: Config {
            name: name.to_string(),
            plugin: of("plugin").as_str().map(|s| s.replace('.', "/")),
            required: of("required") == true,
            ..Default::default()
        },
        refmap,
        classes,
    })
}

fn known(annotation: &str) -> bool {
    annotation.starts_with(PACKAGE) || annotation.contains("/mixinextras/")
}

/// Markers that say nothing about whether a mixin applies.
fn harmless(annotation: &str) -> bool {
    known(annotation)
        || [
            "Ljava/lang/",
            "Lkotlin/",
            "Lorg/jetbrains/",
            "Ljavax/annotation/",
            "Lnet/fabricmc/api/",
            "Lnet/minecraftforge/api/distmarker/",
            "Lnet/neoforged/api/distmarker/",
            "Lorg/jspecify/",
            "Lcom/google/",
            "Lorg/checkerframework/",
            "Ledu/umd/",
        ]
        .iter()
        .any(|p| annotation.starts_with(p))
}

fn simple(annotation: &str) -> &str {
    annotation.rsplit(['/', '$']).next().unwrap_or(annotation).trim_end_matches(';')
}

fn internal(s: &str) -> String {
    s.strip_prefix('L').and_then(|s| s.strip_suffix(';')).unwrap_or(s).replace('.', "/")
}

fn int(a: &Annotation, name: &str) -> Option<i32> {
    match a.get(name) {
        Some(Element::Int(n)) => Some(*n),
        _ => None,
    }
}

fn texts<'a>(a: &'a Annotation, name: &str) -> Vec<&'a str> {
    a.get(name).map(Element::items).unwrap_or_default().iter().filter_map(Element::text).collect()
}

fn parts<'a>(a: &'a Annotation, name: &str) -> Vec<&'a Annotation> {
    let items = a.get(name).map(Element::items).unwrap_or_default();
    items.iter().filter_map(|e| if let Element::Annotation(a) = e { Some(a) } else { None }).collect()
}

/// Read a class that carries `@Mixin`. `class` and `config` are its places in the index.
pub fn read(c: &Full, s: &Setup, class: u32, config: u32, server_only: bool) -> Option<Mixin> {
    let mixin = c.annotations.iter().find(|a| a.kind == MIXIN)?;
    let refmap = &s.refmap["mappings"][c.name];
    // The map is written without the spaces that some authors use.
    let real = |s: &str| {
        let found = refmap[s].as_str().or_else(|| refmap[s.split_whitespace().collect::<String>()].as_str());
        found.unwrap_or(s).to_string()
    };
    let mut targets: Vec<String> = vec![];
    for e in mixin.get("value").map(Element::items).unwrap_or_default() {
        if let Element::Class(d) = e {
            targets.push(internal(d));
        }
    }
    targets.extend(texts(mixin, "targets").into_iter().map(|t| internal(&real(t))));
    let mut m = Mixin {
        class,
        config,
        server_only,
        priority: int(mixin, "priority").unwrap_or(s.priority),
        pseudo: c.annotations.iter().any(|a| simple(&a.kind) == "Pseudo"),
        conditional: c.annotations.iter().any(|a| !harmless(&a.kind)),
        ..Default::default()
    };
    for i in c.annotations.iter().filter(|a| simple(&a.kind) == "Implements").flat_map(|a| parts(a, "value")) {
        if let Some(Element::Class(d)) = i.get("iface") {
            m.adds.push(internal(d));
        }
    }
    // A mixin may name itself where it means the class it becomes a part of.
    let target = targets.first().cloned().unwrap_or_default();
    let own = |d: &str| d.replace(&format!("L{};", c.name), &format!("L{target};"));

    for f in &c.fields {
        if let Some(a) = f.annotations.iter().find(|a| simple(&a.kind) == "Shadow" && known(&a.kind)) {
            let mut names = vec![f.name.to_string()];
            names.extend(texts(a, "aliases").into_iter().map(str::to_string));
            m.needs.push(Need { field: true, names, desc: Some(own(f.desc)), accessor: false });
        }
    }
    for f in &c.methods {
        let odd = f.annotations.iter().any(|a| !harmless(&a.kind));
        for a in f.annotations.iter().filter(|a| known(&a.kind)) {
            let base = Hook { handler: f.name.into(), require: require(a, f, s.require), odd, ..Default::default() };
            let hook = |kind: u8| Hook { kind, methods: methods(a, &real), points: points(a, &real), ..base.clone() };
            match simple(&a.kind) {
                "Shadow" => {
                    let prefix = a.get("prefix").and_then(Element::text).unwrap_or("shadow$");
                    let mut names = vec![f.name.strip_prefix(prefix).unwrap_or(f.name).to_string()];
                    names.extend(texts(a, "aliases").into_iter().map(str::to_string));
                    m.needs.push(Need { field: false, names, desc: Some(own(f.desc)), accessor: false });
                }
                "Overwrite" => {
                    let mut names = vec![f.name.to_string()];
                    names.extend(texts(a, "aliases").into_iter().map(str::to_string));
                    m.needs.push(Need { field: false, names, desc: Some(own(f.desc)), accessor: false });
                    m.overwrites.push(Overwrite { name: f.name.into(), desc: own(f.desc), body: body(c, f, &SameNames) });
                }
                "Accessor" => m.needs.extend(accessor(a, f, true, &real)),
                "Invoker" => m.needs.extend(accessor(a, f, false, &real)),
                "Inject" => m.hooks.push(Hook { cancellable: int(a, "cancellable") == Some(1), ..hook(kind::INJECT) }),
                "Redirect" => m.hooks.push(hook(kind::REDIRECT)),
                "ModifyConstant" => m.hooks.push(Hook { points: constants(a, f.desc), ..hook(kind::CONSTANT) }),
                "ModifyArg" | "ModifyArgs" | "ModifyVariable" | "ModifyExpressionValue" | "ModifyReturnValue" | "ModifyReceiver" => {
                    m.hooks.push(hook(kind::MODIFY));
                }
                "WrapOperation" | "WrapWithCondition" | "WrapMethod" => m.hooks.push(hook(kind::WRAP)),
                _ => {}
            }
        }
    }
    m.targets = targets;
    Some(m)
}

fn require(a: &Annotation, m: &crate::classfile::Member, default: i32) -> i32 {
    match int(a, "require").filter(|n| *n > -1) {
        Some(n) => n,
        // Members of a group answer for each other.
        None if m.annotations.iter().any(|a| simple(&a.kind) == "Group") => 0,
        None => default,
    }
}

/// `getFoo` and `isFoo` read `foo`; `callFoo` and `invokeFoo` call it; `newFoo` makes one.
fn accessor(a: &Annotation, m: &crate::classfile::Member, field: bool, real: &dyn Fn(&str) -> String) -> Option<Need> {
    let (args, ret) = m.desc.strip_prefix('(')?.split_once(')')?;
    let said = a.get("value").and_then(Element::text).filter(|s| !s.is_empty()).map(str::to_string);
    let name = match said {
        Some(s) => s,
        None => {
            let name = m.name.split("_$md").next().unwrap_or(m.name);
            let prefixes = ["get", "is", "set", "call", "invoke", "new", "create"];
            let (prefix, rest) = prefixes.iter().find_map(|p| Some((*p, name.strip_prefix(p)?)))?;
            if !rest.starts_with(|c: char| c.is_ascii_uppercase()) {
                return None;
            }
            if !field && matches!(prefix, "new" | "create") {
                "<init>".into()
            } else if rest.to_uppercase() == rest {
                // The name of a constant.
                rest.to_string()
            } else {
                lower_first(rest)
            }
        }
    };
    let s = selector(&real(&name));
    if s.odd {
        return None;
    }
    if field {
        let desc = if args.is_empty() { ret } else { args };
        return Some(Need { field, names: vec![s.name?], desc: Some(desc.into()), accessor: true });
    }
    // A factory gives back the object, while the constructor itself gives nothing.
    let (name, desc) = match s.name.as_deref() {
        Some("<init>") | None => ("<init>".to_string(), format!("({args})V")),
        Some(n) => (n.to_string(), m.desc.to_string()),
    };
    Some(Need { field, names: vec![name], desc: Some(desc), accessor: true })
}

fn lower_first(s: &str) -> String {
    let mut it = s.chars();
    it.next().map(|c| c.to_lowercase().chain(it).collect()).unwrap_or_default()
}

fn methods(a: &Annotation, real: &dyn Fn(&str) -> String) -> Vec<Selector> {
    let mut out: Vec<Selector> = texts(a, "method").into_iter().map(|s| selector(&real(s))).collect();
    if a.get("target").is_some() {
        // `@Desc`, which spells the target out in parts.
        out.push(Selector { odd: true, ..Default::default() });
    }
    out
}

/// `Lowner;name(args)ret`, `owner.name(args)ret`, `name:Ltype;`, `name`, with a quantifier.
pub fn selector(s: &str) -> Selector {
    let s = s.trim();
    if s.starts_with('@') || s.ends_with('/') || s.contains("->") {
        return Selector { odd: true, ..Default::default() };
    }
    let s: String = s.split_whitespace().collect();
    let (head, desc) = match (s.find('('), s.find(':')) {
        (Some(i), _) => (&s[..i], Some(&s[i..])),
        (None, Some(i)) => (&s[..i], Some(&s[i + 1..])),
        _ => (s.as_str(), None),
    };
    let (mut owner, mut name) = if let Some((o, n)) = head.rsplit_once('.') {
        (Some(internal(o)), n)
    } else if let Some((o, n)) = head.strip_prefix('L').and_then(|h| h.split_once(';')) {
        (Some(o.to_string()), n)
    } else {
        (None, head)
    };
    if owner.is_none() && name.contains('/') {
        (owner, name) = (Some(name.to_string()), "");
    }
    let bare = name.split('{').next().unwrap_or(name);
    let name = bare.trim_end_matches(['*', '+']);
    Selector {
        owner,
        name: (!name.is_empty()).then(|| name.to_string()),
        desc: desc.filter(|d| !d.is_empty()).map(str::to_string),
        odd: false,
    }
}

fn points(a: &Annotation, real: &dyn Fn(&str) -> String) -> Vec<Point> {
    let sliced = a.get("slice").is_some();
    let mut out: Vec<Point> = parts(a, "at")
        .into_iter()
        .map(|p| {
            let at = p.get("value").and_then(Element::text).unwrap_or_default().to_string();
            Point {
                target: p.get("target").and_then(Element::text).filter(|t| !t.is_empty()).map(|t| selector(&real(t))),
                ordinal: int(p, "ordinal").unwrap_or(-1),
                opcode: int(p, "opcode").unwrap_or(-1),
                sliced: sliced || p.get("slice").is_some(),
                // `@Desc` and arguments narrow the search in ways that are not followed here.
                at: if p.get("desc").is_some() || (p.get("args").is_some() && at == "INVOKE") { "?".into() } else { at },
                constant: None,
            }
        })
        .collect();
    if !parts(a, "constant").is_empty() {
        out.push(Point { at: "?".into(), ordinal: -1, opcode: -1, ..Default::default() });
    }
    out
}

/// What `@ModifyConstant` looks for.
fn constants(a: &Annotation, handler: &str) -> Vec<Point> {
    let sliced = a.get("slice").is_some();
    let list = parts(a, "constant");
    let any = || Point { at: "?".into(), ordinal: -1, opcode: -1, sliced, ..Default::default() };
    if list.is_empty() {
        return vec![any()];
    }
    let ints = handler.starts_with("(I");
    list.into_iter()
        .map(|c| {
            // Comparisons with zero have no constant in the code.
            if c.get("expandZeroConditions").is_some() {
                return any();
            }
            let value = if let Some(n) = int(c, "intValue").filter(|_| ints) {
                Constant::Int(n)
            } else if let Some(s) = c.get("stringValue").and_then(Element::text) {
                return point(constant(&Constant::Text(s)), c, sliced);
            } else if let Some(Element::Number(tag, bits)) = ["floatValue", "doubleValue", "longValue"].iter().find_map(|k| c.get(k)) {
                match tag {
                    b'F' => Constant::Float(*bits as u32),
                    b'J' => Constant::Long(*bits),
                    _ => Constant::Double(*bits),
                }
            } else {
                return any();
            };
            point(constant(&value), c, sliced)
        })
        .collect()
}

fn point(i: Insn, a: &Annotation, sliced: bool) -> Point {
    Point {
        at: "CONSTANT".into(),
        ordinal: int(a, "ordinal").unwrap_or(-1),
        opcode: -1,
        sliced: sliced || a.get("slice").is_some(),
        constant: Some(i),
        target: None,
    }
}

// ---------------------------------------------------------------- comparing with the target

/// The class a mixin changes, as it will be when the game runs.
pub trait Target {
    /// `(name and descriptor, only name)` of every method, with its code.
    fn methods(&self) -> &[Method];
    fn has(&self, member: Key) -> bool;
    /// Whether any field or method has this name, whatever its type.
    fn has_name(&self, name: Key) -> bool;
}

#[derive(Debug, Clone, Default)]
pub struct Method {
    pub key: Key,
    pub name: Key,
    pub body: Vec<Insn>,
    /// Static ones cannot be told apart later, and matter for constructors only.
    pub is_static: bool,
}

/// What a hook finds in the methods it names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reach {
    /// None of the methods exists.
    pub no_method: bool,
    /// `(method, number of the instruction)`
    pub places: Vec<(Key, u32)>,
    /// Something could not be worked out, so `places` may be too short.
    pub unsure: bool,
}

pub fn reach(h: &Hook, methods: &[Method]) -> Reach {
    let mut out = Reach { unsure: h.odd || h.methods.is_empty(), ..Default::default() };
    let mut chosen: Vec<&Method> = vec![];
    for s in &h.methods {
        if s.odd {
            out.unsure = true;
            continue;
        }
        chosen.extend(methods.iter().filter(|m| match (&s.name, &s.desc) {
            (Some(n), Some(d)) => m.key == member(n, d),
            (Some(n), None) => m.name == key(n),
            (None, _) => true,
        }));
        // Only a descriptor, or nothing: allowed, but rare enough to leave alone.
        out.unsure |= s.name.is_none();
    }
    if chosen.is_empty() {
        out.no_method = !out.unsure;
        return out;
    }
    if h.kind == kind::WRAP && h.points.is_empty() {
        out.places.extend(chosen.iter().map(|m| (m.key, u32::MAX)));
        return out;
    }
    for m in chosen {
        for p in &h.points {
            match find(p, &m.body) {
                Some(list) => out.places.extend(list.into_iter().map(|i| (m.key, i))),
                None => out.unsure = true,
            }
        }
    }
    out
}

/// Positions where a point matches, `u32::MAX` for the start or the end. `None` when it cannot be told.
fn find(p: &Point, body: &[Insn]) -> Option<Vec<u32>> {
    let test: Box<dyn Fn(&Insn) -> bool> = match p.at.as_str() {
        "HEAD" | "TAIL" | "RETURN" => return Some(vec![u32::MAX]),
        "INVOKE" | "INVOKE_ASSIGN" => {
            let t = match &p.target {
                Some(t) if t.odd => return None,
                Some(t) => triple(t),
                None => (None, None, None),
            };
            Box::new(move |i| i.op == insn::INVOKE && fits(t, i))
        }
        "FIELD" => {
            let t = match &p.target {
                Some(t) if t.odd => return None,
                Some(t) => triple(t),
                None => (None, None, None),
            };
            let want: Option<u8> = match p.opcode {
                0xb2 => Some(insn::GET_STATIC),
                0xb3 => Some(insn::PUT_STATIC),
                0xb4 => Some(insn::GET),
                0xb5 => Some(insn::PUT),
                -1 => None,
                // Array access next to the field.
                _ => return None,
            };
            let is_field = |op: u8| matches!(op, insn::GET | insn::PUT | insn::GET_STATIC | insn::PUT_STATIC);
            Box::new(move |i| is_field(i.op) && want.is_none_or(|w| w == i.op) && fits(t, i))
        }
        "NEW" => {
            let t = p.target.as_ref().filter(|t| !t.odd)?;
            // `a/B`, `La/B;`, or a constructor as `(args)La/B;`.
            let class = match (&t.owner, &t.desc, &t.name) {
                (Some(o), _, _) => o.clone(),
                (None, Some(d), None) => internal(d.rsplit(')').next()?),
                (None, None, Some(n)) => internal(n),
                _ => return None,
            };
            let want = short(key(&class));
            Box::new(move |i| i.op == insn::NEW && i.a == want)
        }
        "CONSTANT" => {
            let want = p.constant?;
            Box::new(move |i| *i == want)
        }
        _ => return None,
    };
    let mut hits: Vec<u32> = body.iter().enumerate().filter(|(_, i)| test(i)).map(|(n, _)| n as u32).collect();
    if p.sliced {
        // Which of them lie in the slice is not worked out. None at all is certain anyway.
        return if hits.is_empty() { Some(hits) } else { None };
    }
    if p.ordinal >= 0 {
        hits = hits.get(p.ordinal as usize).copied().into_iter().collect();
    }
    Some(hits)
}

type Triple = (Option<u32>, Option<u32>, Option<u32>);

fn triple(s: &Selector) -> Triple {
    let h = |v: &Option<String>| v.as_deref().map(|v| short(key(v)));
    (h(&s.owner), h(&s.name), h(&s.desc))
}

fn fits((owner, name, desc): Triple, i: &Insn) -> bool {
    owner.is_none_or(|v| v == i.a) && name.is_none_or(|v| v == i.b) && desc.is_none_or(|v| v == i.c)
}

/// Whether the target has what a shadow, accessor or overwrite asks for.
pub fn has(n: &Need, t: &dyn Target) -> bool {
    n.names.iter().any(|name| match &n.desc {
        Some(d) => t.has(member(name, d)),
        None => t.has_name(key(name)),
    })
}

pub fn is_method(kind: RefKind) -> bool {
    kind != RefKind::Field
}

pub fn is_static(access: u16) -> bool {
    access & ACC_STATIC != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors() {
        let s = |o: Option<&str>, n: Option<&str>, d: Option<&str>| Selector {
            owner: o.map(Into::into),
            name: n.map(Into::into),
            desc: d.map(Into::into),
            odd: false,
        };
        assert_eq!(selector("Lnet/minecraft/A;tick(ZF)V"), s(Some("net/minecraft/A"), Some("tick"), Some("(ZF)V")));
        assert_eq!(selector("net.minecraft.A.tick (Z)V"), s(Some("net/minecraft/A"), Some("tick"), Some("(Z)V")));
        assert_eq!(selector("tick*"), s(None, Some("tick"), None));
        assert_eq!(selector("field_1:Ljava/util/List;"), s(None, Some("field_1"), Some("Ljava/util/List;")));
        assert_eq!(selector("Lnet/minecraft/A;f:I"), s(Some("net/minecraft/A"), Some("f"), Some("I")));
        assert_eq!(selector("net/minecraft/A"), s(Some("net/minecraft/A"), None, None));
        assert_eq!(selector("*").name, None);
        assert!(selector("@MixinSquared:Handler").odd && selector("/^get/").odd);
    }

    #[test]
    fn points_count_what_matches() {
        let call = |o: &str, n: &str| Insn { op: insn::INVOKE, a: short(key(o)), b: short(key(n)), c: short(key("()V")) };
        let body = vec![call("A", "x"), call("B", "x"), call("A", "x"), Insn { op: insn::NEW, a: short(key("C")), b: 0, c: 0 }];
        let p = |at: &str, target: &str, ordinal: i32| Point {
            at: at.into(),
            target: Some(selector(target)),
            ordinal,
            opcode: -1,
            ..Default::default()
        };
        assert_eq!(find(&p("INVOKE", "LA;x()V", -1), &body), Some(vec![0, 2]));
        assert_eq!(find(&p("INVOKE", "x()V", 1), &body), Some(vec![1]));
        assert_eq!(find(&p("INVOKE", "LA;x()V", 5), &body), Some(vec![]));
        assert_eq!(find(&p("INVOKE", "LA;y()V", -1), &body), Some(vec![]));
        assert_eq!(find(&p("NEW", "C", -1), &body), Some(vec![3]));
        assert_eq!(find(&p("NEW", "()LC;", -1), &body), Some(vec![3]));
        assert_eq!(find(&p("MIXINEXTRAS:EXPRESSION", "", -1), &body), None);
        let sliced = Point { sliced: true, ..p("INVOKE", "LA;x()V", -1) };
        assert_eq!(find(&sliced, &body), None, "which ones is not known");
        assert_eq!(find(&Point { sliced: true, ..p("INVOKE", "LA;y()V", -1) }, &body), Some(vec![]), "none is none");
    }
}
