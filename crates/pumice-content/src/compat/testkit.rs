//! Small mods and a small game, made by hand, for the tests of the check.

use super::{Around, Candidate, CompatReport, Installed};
use crate::classfile::{ACC_ABSTRACT, ACC_INTERFACE, Annotation, Element};
use crate::modfile;
use crate::modfile::tests::jar;
use crate::scan::entry_from;
use pumice_base::content::ContentKind;
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;

/// An instruction, or a few of them.
#[derive(Clone)]
pub enum I {
    Static(&'static str, &'static str, &'static str),
    Virtual(&'static str, &'static str, &'static str),
    GetStatic(&'static str, &'static str, &'static str),
    /// Only runs under a condition.
    Maybe(Vec<I>),
    /// Errors about missing classes are caught.
    Try(Vec<I>),
}

#[derive(Clone)]
pub struct M {
    pub access: u16,
    pub name: &'static str,
    pub desc: &'static str,
    pub notes: Vec<Annotation>,
    pub code: Option<Vec<I>>,
}

#[derive(Clone)]
pub struct C {
    pub name: &'static str,
    pub parent: &'static str,
    pub interfaces: Vec<&'static str>,
    pub access: u16,
    pub major: u16,
    pub notes: Vec<Annotation>,
    pub methods: Vec<M>,
}

pub fn class(name: &'static str, methods: Vec<M>) -> C {
    C { name, parent: "java/lang/Object", interfaces: vec![], access: 0x21, major: 65, notes: vec![], methods }
}

pub fn interface(name: &'static str, methods: Vec<M>) -> C {
    let methods = methods.into_iter().map(|m| M { access: 1 | ACC_ABSTRACT, code: None, ..m }).collect();
    C { access: 1 | ACC_INTERFACE | ACC_ABSTRACT, ..class(name, methods) }
}

pub fn method(name: &'static str, code: Vec<I>) -> M {
    M { access: 1, name, desc: "()V", notes: vec![], code: Some(code) }
}

pub fn note(kind: &str, values: &[(&str, Element)]) -> Annotation {
    Annotation { kind: kind.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
}

/// A mixin for one class.
pub fn mixin(name: &'static str, target: &str, methods: Vec<M>) -> C {
    let value = Element::Array(vec![Element::Class(format!("L{target};"))]);
    C { notes: vec![note(super::mixin::MIXIN, &[("value", value)])], ..class(name, methods) }
}

/// `@Inject`, `@Redirect`... into `method`, at a call when one is given.
pub fn hook(kind: &str, method: &str, at: Option<&str>) -> M {
    let point = match at {
        Some(t) => vec![("value", Element::Text("INVOKE".into())), ("target", Element::Text(t.into()))],
        None => vec![("value", Element::Text("HEAD".into()))],
    };
    let at = note("Lorg/spongepowered/asm/mixin/injection/At;", &point);
    // `@Inject` takes several places, the others one.
    let at = if kind == "Inject" { Element::Array(vec![Element::Annotation(at)]) } else { Element::Annotation(at) };
    let values = [("method", Element::Array(vec![Element::Text(method.into())])), ("at", at)];
    M { notes: vec![note(&format!("Lorg/spongepowered/asm/mixin/injection/{kind};"), &values)], ..self::method("handler", vec![]) }
}

pub fn overwrite(name: &'static str, code: Vec<I>) -> M {
    M { notes: vec![note("Lorg/spongepowered/asm/mixin/Overwrite;", &[])], ..method(name, code) }
}

#[derive(Default)]
pub struct Asm {
    pool: Vec<u8>,
    n: u16,
    known: Vec<(Vec<u8>, u16)>,
}

impl Asm {
    fn add(&mut self, bytes: Vec<u8>) -> u16 {
        if let Some((_, i)) = self.known.iter().find(|(k, _)| *k == bytes) {
            return *i;
        }
        self.pool.extend(&bytes);
        self.n += 1;
        self.known.push((bytes, self.n));
        self.n
    }
    fn utf(&mut self, s: &str) -> u16 {
        let mut b = vec![1];
        b.extend((s.len() as u16).to_be_bytes());
        b.extend(s.as_bytes());
        self.add(b)
    }
    fn pair(&mut self, tag: u8, a: u16, b: u16) -> u16 {
        let mut v = vec![tag];
        v.extend(a.to_be_bytes());
        v.extend(b.to_be_bytes());
        self.add(v)
    }
    fn class(&mut self, s: &str) -> u16 {
        let i = self.utf(s).to_be_bytes();
        self.add(vec![7, i[0], i[1]])
    }
    fn member(&mut self, tag: u8, owner: &str, name: &str, desc: &str) -> u16 {
        let (o, n, d) = (self.class(owner), self.utf(name), self.utf(desc));
        let nt = self.pair(12, n, d);
        self.pair(tag, o, nt)
    }
    fn element(&mut self, e: &Element, out: &mut Vec<u8>) {
        match e {
            Element::Int(v) => {
                let mut b = vec![3];
                b.extend(v.to_be_bytes());
                let i = self.add(b);
                out.push(b'I');
                out.extend(i.to_be_bytes());
            }
            Element::Text(s) | Element::Class(s) => {
                let i = self.utf(s);
                out.push(if matches!(e, Element::Text(_)) { b's' } else { b'c' });
                out.extend(i.to_be_bytes());
            }
            Element::Annotation(a) => {
                out.push(b'@');
                self.annotation(a, out);
            }
            Element::Array(v) => {
                out.push(b'[');
                out.extend((v.len() as u16).to_be_bytes());
                v.iter().for_each(|e| self.element(e, out));
            }
            _ => unreachable!(),
        }
    }
    fn annotation(&mut self, a: &Annotation, out: &mut Vec<u8>) {
        out.extend(self.utf(&a.kind).to_be_bytes());
        out.extend((a.values.len() as u16).to_be_bytes());
        for (k, v) in &a.values {
            out.extend(self.utf(k).to_be_bytes());
            self.element(v, out);
        }
    }
    fn attribute(&mut self, name: &str, body: Vec<u8>, out: &mut Vec<u8>) {
        out.extend(self.utf(name).to_be_bytes());
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
    }
    fn notes(&mut self, list: &[Annotation], out: &mut Vec<u8>) {
        let mut body = (list.len() as u16).to_be_bytes().to_vec();
        list.iter().for_each(|a| self.annotation(a, &mut body));
        self.attribute("RuntimeInvisibleAnnotations", body, out);
    }
    fn code(&mut self, list: &[I], out: &mut Vec<u8>, guards: &mut Vec<(u16, u16)>) {
        for i in list {
            match i {
                I::Static(o, n, d) => self.op(0xb8, 10, (o, n, d), out),
                I::Virtual(o, n, d) => self.op(0xb6, 10, (o, n, d), out),
                I::GetStatic(o, n, d) => self.op(0xb2, 9, (o, n, d), out),
                I::Maybe(inner) => {
                    let mut body = vec![];
                    self.code(inner, &mut body, &mut vec![]);
                    // iconst_0, ifeq over the body
                    out.extend([0x03, 0x99]);
                    out.extend((body.len() as u16 + 3).to_be_bytes());
                    out.extend(body);
                }
                I::Try(inner) => {
                    let from = out.len() as u16;
                    self.code(inner, out, guards);
                    guards.push((from, out.len() as u16));
                }
            }
        }
    }
    fn op(&mut self, code: u8, tag: u8, (o, n, d): (&str, &str, &str), out: &mut Vec<u8>) {
        let i = self.member(tag, o, n, d);
        out.push(code);
        out.extend(i.to_be_bytes());
    }

    pub fn build(mut self, c: &C) -> Vec<u8> {
        let mut body = vec![];
        let (this, parent) = (self.class(c.name), self.class(c.parent));
        [c.access, this, parent, c.interfaces.len() as u16].iter().for_each(|v| body.extend(v.to_be_bytes()));
        for i in &c.interfaces {
            body.extend(self.class(i).to_be_bytes());
        }
        body.extend([0, 0]);
        body.extend((c.methods.len() as u16).to_be_bytes());
        for m in &c.methods {
            let (n, d) = (self.utf(m.name), self.utf(m.desc));
            [m.access, n, d, m.code.is_some() as u16 + !m.notes.is_empty() as u16].iter().for_each(|v| body.extend(v.to_be_bytes()));
            if let Some(list) = &m.code {
                let (mut code, mut guards) = (vec![], vec![]);
                self.code(list, &mut code, &mut guards);
                code.push(0xb1);
                let mut a = vec![0, 4, 0, 4];
                a.extend((code.len() as u32).to_be_bytes());
                a.extend(&code);
                a.extend((guards.len() as u16).to_be_bytes());
                for (from, to) in guards {
                    let kind = self.class("java/lang/NoClassDefFoundError");
                    [from, to, code.len() as u16 - 1, kind].iter().for_each(|v| a.extend(v.to_be_bytes()));
                }
                a.extend([0, 0]);
                self.attribute("Code", a, &mut body);
            }
            if !m.notes.is_empty() {
                self.notes(&m.notes, &mut body);
            }
        }
        body.extend((!c.notes.is_empty() as u16).to_be_bytes());
        if !c.notes.is_empty() {
            self.notes(&c.notes, &mut body);
        }
        let mut out = 0xCAFE_BABEu32.to_be_bytes().to_vec();
        out.extend([0, 0]);
        out.extend(c.major.to_be_bytes());
        out.extend((self.n + 1).to_be_bytes());
        out.extend(&self.pool);
        out.extend(body);
        out
    }
}

/// A jar on its way to disk.
#[derive(Default, Clone)]
pub struct Jar {
    files: Vec<(String, Vec<u8>)>,
}

impl Jar {
    pub fn file(mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.files.push((name.into(), bytes.into()));
        self
    }
    pub fn classes(mut self, list: Vec<C>) -> Self {
        for c in list {
            self.files.push((format!("{}.class", c.name), Asm::default().build(&c)));
        }
        self
    }
    /// A mod for Fabric. `more` is added to its description.
    pub fn fabric(self, id: &str, version: &str, more: &str) -> Self {
        let more = if more.is_empty() { String::new() } else { format!(",{more}") };
        self.file("fabric.mod.json", format!(r#"{{"schemaVersion":1,"id":"{id}","name":"{id}","version":"{version}"{more}}}"#))
    }
    pub fn neoforge(self, id: &str, version: &str, more: &str) -> Self {
        let toml = format!(
            "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"x\"\n[[mods]]\nmodId=\"{id}\"\ndisplayName=\"{id}\"\nversion=\"{version}\"\n{more}\n"
        );
        self.file("META-INF/neoforge.mods.toml", toml)
    }
    /// A mixin configuration that insists on every hook.
    pub fn mixins(self, id: &str, names: &[&str], more: &str) -> Self {
        let list = names.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(",");
        let json = format!(r#"{{"required":true,"package":"{id}.mixin","injectors":{{"defaultRequire":1}},"mixins":[{list}]{more}}}"#);
        self.file(&format!("{id}.mixins.json"), json)
    }
    pub fn bytes(&self, dir: &Path) -> Vec<u8> {
        let p = dir.join("inner.tmp.jar");
        self.write(&p);
        std::fs::read(&p).unwrap()
    }
    pub fn write(&self, path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let files: Vec<(&str, &[u8])> = self.files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        jar(path, &files);
    }
}

/// A launcher with one instance and a tiny game.
pub struct Bench {
    pub dir: tempfile::TempDir,
    pub ctx: Ctx,
    pub inst: Arc<Instance>,
    pub around: Around,
    pub list: Vec<Candidate>,
}

pub const TICK: &str = "Lnet/minecraft/client/Font;draw()V";

impl Bench {
    pub fn new(loader: LoaderKind) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let loader = Loader { kind: loader, version: "21.1.1".into() };
        ctx.instances.create(Instance::new("i".into(), "I".into(), "1.21.1".into(), Some(loader))).unwrap();
        let inst = ctx.instances.get("i").unwrap();
        let game = dir.path().join("game.jar");
        let draw = || I::Virtual("net/minecraft/client/Font", "draw", "()V");
        Jar::default()
            .classes(vec![
                class("net/minecraft/client/Minecraft", vec![method("tick", vec![draw(), draw()]), method("close", vec![])]),
                class("net/minecraft/client/Font", vec![method("draw", vec![])]),
                class("net/minecraft/server/Late", vec![method("tick", vec![draw()])]),
            ])
            .write(&game);
        let around = Around { installed: Some(Installed { jars: vec![game], java: Some(21) }), ..Default::default() };
        Self { dir, ctx, inst, around, list: vec![] }
    }

    /// Put a mod into the instance, or change the one of that name.
    pub fn put(&mut self, file: &str, jar: Jar) -> &mut Self {
        let disk = self.dir.path().join("mods").join(file);
        jar.write(&disk);
        let meta = modfile::inspect(&disk).unwrap();
        let mut entry =
            entry_from(&format!("mods/{file}"), ContentKind::Mod, Some(&meta), self.inst.loader.as_ref().map(|l| l.kind.as_str()));
        (entry.sha1, entry.size) = sha1_file(&disk).unwrap();
        entry.added_at = self.list.len() as i64;
        self.list.retain(|c| c.entry.path != entry.path);
        self.list.push(Candidate { entry, meta: Some(Arc::new(meta)), disk });
        self
    }

    pub fn check(&self) -> CompatReport {
        super::run(&self.ctx, &self.inst, &self.list, &self.around).unwrap()
    }
}
