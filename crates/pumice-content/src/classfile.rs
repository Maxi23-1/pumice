//! Just enough of the Java class-file format to read annotations.
//!
//! The parser never trusts a length: every read is checked, so a damaged or hostile class gives
//! `None` instead of a panic.

/// A position in the bytes of a class.
struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[derive(Clone, Copy)]
enum Const<'a> {
    Utf8(&'a [u8]),
    Int(i32),
    /// Class and string entries point at text.
    Ref(u16),
    Other,
}

struct Pool<'a>(Vec<Const<'a>>);

impl Pool<'_> {
    fn text(&self, i: u16) -> Option<String> {
        match self.0.get(i as usize)? {
            // Names are ASCII in practice; modified UTF-8 only differs for characters nobody uses.
            Const::Utf8(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Const::Ref(j) => match self.0.get(*j as usize)? {
                Const::Utf8(b) => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            },
            _ => None,
        }
    }
    fn int(&self, i: u16) -> Option<i32> {
        match self.0.get(i as usize)? {
            Const::Int(n) => Some(*n),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Int(i32),
    /// Strings, and enum constants by name.
    Text(String),
    /// A type descriptor such as `Lnet/minecraft/client/Minecraft;`.
    Class(String),
    Annotation(Annotation),
    Array(Vec<Element>),
    Other,
}

impl Element {
    /// A single value counts as a list of one, as in Java source.
    pub fn items(&self) -> &[Element] {
        match self {
            Element::Array(v) => v,
            one => std::slice::from_ref(one),
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Element::Text(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Annotation {
    /// Descriptor, for example `Lorg/spongepowered/asm/mixin/Mixin;`.
    pub kind: String,
    pub values: Vec<(String, Element)>,
}

impl Annotation {
    pub fn get(&self, name: &str) -> Option<&Element> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Method {
    pub name: String,
    pub descriptor: String,
    pub annotations: Vec<Annotation>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Class {
    /// Internal name with slashes.
    pub name: String,
    pub annotations: Vec<Annotation>,
    /// Methods that carry annotations; the others are of no interest here.
    pub methods: Vec<Method>,
}

pub fn parse(bytes: &[u8]) -> Option<Class> {
    let mut c = Cur { b: bytes, at: 0 };
    if c.u32()? != 0xCAFE_BABE {
        return None;
    }
    c.take(4)?;
    let count = c.u16()? as usize;
    let mut pool = Vec::with_capacity(count);
    pool.push(Const::Other);
    while pool.len() < count {
        let entry = match c.u8()? {
            1 => {
                let n = c.u16()? as usize;
                Const::Utf8(c.take(n)?)
            }
            3 => Const::Int(c.u32()? as i32),
            4 => {
                c.take(4)?;
                Const::Other
            }
            5 | 6 => {
                c.take(8)?;
                // Long and double use two slots.
                pool.push(Const::Other);
                Const::Other
            }
            7 | 8 => Const::Ref(c.u16()?),
            16 | 19 | 20 => {
                c.take(2)?;
                Const::Other
            }
            9..=12 | 17 | 18 => {
                c.take(4)?;
                Const::Other
            }
            15 => {
                c.take(3)?;
                Const::Other
            }
            _ => return None,
        };
        pool.push(entry);
    }
    let pool = Pool(pool);
    c.take(2)?;
    let name = pool.text(c.u16()?)?;
    c.take(2)?;
    let interfaces = c.u16()? as usize;
    c.take(interfaces * 2)?;

    for _ in 0..c.u16()? {
        c.take(6)?;
        skip_attributes(&mut c)?;
    }
    let mut methods = Vec::new();
    for _ in 0..c.u16()? {
        c.take(2)?;
        let (name, descriptor) = (c.u16()?, c.u16()?);
        let annotations = annotations(&mut c, &pool)?;
        if !annotations.is_empty() {
            methods.push(Method { name: pool.text(name)?, descriptor: pool.text(descriptor)?, annotations });
        }
    }
    let annotations = annotations(&mut c, &pool)?;
    Some(Class { name, annotations, methods })
}

fn skip_attributes(c: &mut Cur) -> Option<()> {
    for _ in 0..c.u16()? {
        c.take(2)?;
        let n = c.u32()? as usize;
        c.take(n)?;
    }
    Some(())
}

/// Both visible and invisible ones: `@Mixin` and `@Overwrite` are kept in the class file only,
/// while `@Inject` and `@Redirect` survive until run time.
fn annotations(c: &mut Cur, pool: &Pool) -> Option<Vec<Annotation>> {
    let mut out = Vec::new();
    for _ in 0..c.u16()? {
        let name = c.u16()?;
        let len = c.u32()? as usize;
        let body = c.take(len)?;
        let wanted = matches!(pool.0.get(name as usize), Some(Const::Utf8(b"RuntimeInvisibleAnnotations" | b"RuntimeVisibleAnnotations")));
        if wanted {
            let mut a = Cur { b: body, at: 0 };
            for _ in 0..a.u16()? {
                out.push(annotation(&mut a, pool, 0)?);
            }
        }
    }
    Some(out)
}

fn annotation(c: &mut Cur, pool: &Pool, depth: u8) -> Option<Annotation> {
    let kind = pool.text(c.u16()?)?;
    let mut values = Vec::new();
    for _ in 0..c.u16()? {
        let name = pool.text(c.u16()?)?;
        values.push((name, element(c, pool, depth)?));
    }
    Some(Annotation { kind, values })
}

fn element(c: &mut Cur, pool: &Pool, depth: u8) -> Option<Element> {
    if depth > 12 {
        return None;
    }
    Some(match c.u8()? {
        b'B' | b'C' | b'I' | b'S' | b'Z' => Element::Int(pool.int(c.u16()?).unwrap_or(0)),
        b'D' | b'F' | b'J' => {
            c.take(2)?;
            Element::Other
        }
        b's' => Element::Text(pool.text(c.u16()?)?),
        b'e' => {
            c.take(2)?;
            Element::Text(pool.text(c.u16()?)?)
        }
        b'c' => Element::Class(pool.text(c.u16()?)?),
        b'@' => Element::Annotation(annotation(c, pool, depth + 1)?),
        b'[' => {
            let n = c.u16()?;
            Element::Array((0..n).map(|_| element(c, pool, depth + 1)).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Assembles small class files by hand.
    #[derive(Default)]
    pub struct Asm {
        pool: Vec<u8>,
        n: u16,
        known: Vec<(String, u16)>,
    }

    impl Asm {
        pub fn utf(&mut self, s: &str) -> u16 {
            if let Some((_, i)) = self.known.iter().find(|(k, _)| k == s) {
                return *i;
            }
            self.pool.push(1);
            self.pool.extend((s.len() as u16).to_be_bytes());
            self.pool.extend(s.as_bytes());
            self.n += 1;
            self.known.push((s.into(), self.n));
            self.n
        }
        fn class(&mut self, s: &str) -> u16 {
            let i = self.utf(s);
            self.pool.push(7);
            self.pool.extend(i.to_be_bytes());
            self.n += 1;
            self.n
        }
        fn int(&mut self, v: i32) -> u16 {
            self.pool.push(3);
            self.pool.extend(v.to_be_bytes());
            self.n += 1;
            self.n
        }
        fn element(&mut self, e: &Element, out: &mut Vec<u8>) {
            let mut simple = |tag: u8, i: u16| {
                out.push(tag);
                out.extend(i.to_be_bytes());
            };
            match e {
                Element::Int(v) => {
                    let i = self.int(*v);
                    simple(b'I', i)
                }
                Element::Text(s) => {
                    let i = self.utf(s);
                    simple(b's', i)
                }
                Element::Class(s) => {
                    let i = self.utf(s);
                    simple(b'c', i)
                }
                Element::Annotation(a) => {
                    out.push(b'@');
                    self.annotation(a, out);
                }
                Element::Array(v) => {
                    out.push(b'[');
                    out.extend((v.len() as u16).to_be_bytes());
                    for e in v {
                        self.element(e, out);
                    }
                }
                Element::Other => unreachable!(),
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
        fn attribute(&mut self, list: &[Annotation], visible: bool) -> Vec<u8> {
            if list.is_empty() {
                return 0u16.to_be_bytes().to_vec();
            }
            let mut body = (list.len() as u16).to_be_bytes().to_vec();
            for a in list {
                self.annotation(a, &mut body);
            }
            let name = self.utf(if visible { "RuntimeVisibleAnnotations" } else { "RuntimeInvisibleAnnotations" });
            let mut out = 1u16.to_be_bytes().to_vec();
            out.extend(name.to_be_bytes());
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(body);
            out
        }

        pub fn build(mut self, class: &Class) -> Vec<u8> {
            // A long in the pool checks that the two-slot rule is respected.
            self.pool.push(5);
            self.pool.extend(7i64.to_be_bytes());
            self.n += 2;
            let this = self.class(&class.name);
            let sup = self.class("java/lang/Object");
            let mut body = Vec::new();
            for v in [0x21u16, this, sup, 0] {
                body.extend(v.to_be_bytes());
            }
            // One field with an attribute that must be skipped.
            let (f, d, k) = (self.utf("field"), self.utf("I"), self.utf("Weird"));
            for v in [1u16, 1, f, d, 1, k] {
                body.extend(v.to_be_bytes());
            }
            body.extend(3u32.to_be_bytes());
            body.extend([1, 2, 3]);
            body.extend((class.methods.len() as u16).to_be_bytes());
            for m in &class.methods {
                let (n, d) = (self.utf(&m.name), self.utf(&m.descriptor));
                for v in [1u16, n, d] {
                    body.extend(v.to_be_bytes());
                }
                let a = self.attribute(&m.annotations, true);
                body.extend(a);
            }
            let a = self.attribute(&class.annotations, false);
            body.extend(a);
            let mut out = 0xCAFE_BABEu32.to_be_bytes().to_vec();
            out.extend([0, 0, 0, 65]);
            out.extend((self.n + 1).to_be_bytes());
            out.extend(&self.pool);
            out.extend(body);
            out
        }
    }

    pub fn ann(kind: &str, values: &[(&str, Element)]) -> Annotation {
        Annotation { kind: kind.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
    }

    fn sample() -> Class {
        Class {
            name: "a/b/MixinX".into(),
            annotations: vec![ann(
                "Lorg/spongepowered/asm/mixin/Mixin;",
                &[("value", Element::Array(vec![Element::Class("Lnet/minecraft/class_310;".into())])), ("priority", Element::Int(1100))],
            )],
            methods: vec![Method {
                name: "onTick".into(),
                descriptor: "()V".into(),
                annotations: vec![ann(
                    "Lx/Inject;",
                    &[
                        ("method", Element::Array(vec![Element::Text("tick".into())])),
                        ("at", Element::Annotation(ann("Lx/At;", &[("value", Element::Text("HEAD".into()))]))),
                    ],
                )],
            }],
        }
    }

    #[test]
    fn round_trip() {
        let c = sample();
        assert_eq!(parse(&Asm::default().build(&c)), Some(c));
    }

    #[test]
    fn damaged_files_never_panic() {
        let good = Asm::default().build(&sample());
        for i in 0..good.len() {
            assert_eq!(parse(&good[..i]), None);
            for x in [0x00, 0xff, 0x7f] {
                let mut bad = good.clone();
                bad[i] = x;
                let _ = parse(&bad);
            }
        }
    }
}
