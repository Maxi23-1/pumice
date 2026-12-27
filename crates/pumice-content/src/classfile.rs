//! Just enough of the Java class-file format to read annotations, and with [`Full`] also what a class
//! has, what it calls and in which order.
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
    Float(u32),
    /// Long and double, as they are in the file.
    Wide(u8, u64),
    /// Class, string and method type entries point at text.
    Ref(u8, u16),
    /// Field, method and interface method: the class, and its name with the descriptor.
    Member(u8, u16, u16),
    NameType(u16, u16),
    /// A method handle points at a member.
    Handle(u16),
    Other,
}

struct Pool<'a>(Vec<Const<'a>>);

/// A field or method another class is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberRef<'a> {
    /// Internal name of the class, or an array type.
    pub owner: &'a str,
    pub name: &'a str,
    pub desc: &'a str,
    pub kind: RefKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Field,
    Method,
    InterfaceMethod,
}

impl<'a> Pool<'a> {
    fn str(&self, i: u16) -> Option<&'a str> {
        match self.0.get(i as usize)? {
            // A name that is not plain text belongs to an obfuscated class. All of them look the same
            // here, which can only hide a problem, never invent one.
            Const::Utf8(b) => Some(std::str::from_utf8(b).unwrap_or("\u{fffd}")),
            _ => None,
        }
    }
    fn class(&self, i: u16) -> Option<&'a str> {
        match self.0.get(i as usize)? {
            Const::Ref(7, j) => self.str(*j),
            _ => None,
        }
    }
    fn member(&self, i: u16) -> Option<MemberRef<'a>> {
        let Const::Member(tag, class, nt) = *self.0.get(i as usize)? else { return None };
        let Const::NameType(name, desc) = *self.0.get(nt as usize)? else { return None };
        let kind = match tag {
            9 => RefKind::Field,
            10 => RefKind::Method,
            _ => RefKind::InterfaceMethod,
        };
        Some(MemberRef { owner: self.class(class)?, name: self.str(name)?, desc: self.str(desc)?, kind })
    }
}

impl Pool<'_> {
    fn text(&self, i: u16) -> Option<String> {
        match self.0.get(i as usize)? {
            // Names are ASCII in practice; modified UTF-8 only differs for characters nobody uses.
            Const::Utf8(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Const::Ref(_, j) => match self.0.get(*j as usize)? {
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
    /// `F`, `D` or `J` with the bits of the number.
    Number(u8, u64),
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

fn constants<'a>(c: &mut Cur<'a>) -> Option<Pool<'a>> {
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
            4 => Const::Float(c.u32()?),
            tag @ (5 | 6) => {
                let v = (c.u32()? as u64) << 32 | c.u32()? as u64;
                // Long and double use two slots.
                pool.push(Const::Wide(tag, v));
                Const::Other
            }
            tag @ (7 | 8 | 16 | 19 | 20) => Const::Ref(tag, c.u16()?),
            tag @ 9..=11 => Const::Member(tag, c.u16()?, c.u16()?),
            12 => Const::NameType(c.u16()?, c.u16()?),
            15 => {
                c.take(1)?;
                Const::Handle(c.u16()?)
            }
            17 | 18 => {
                c.take(4)?;
                Const::Other
            }
            _ => return None,
        };
        pool.push(entry);
    }
    Some(Pool(pool))
}

pub fn parse(bytes: &[u8]) -> Option<Class> {
    let mut c = Cur { b: bytes, at: 0 };
    if c.u32()? != 0xCAFE_BABE {
        return None;
    }
    c.take(4)?;
    let pool = constants(&mut c)?;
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
        tag @ (b'D' | b'F' | b'J') => match pool.0.get(c.u16()? as usize) {
            Some(Const::Float(v)) => Element::Number(tag, *v as u64),
            Some(Const::Wide(_, v)) => Element::Number(tag, *v),
            _ => Element::Other,
        },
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

// ---------------------------------------------------------------- the whole class

pub const ACC_PRIVATE: u16 = 0x0002;
pub const ACC_STATIC: u16 = 0x0008;
pub const ACC_BRIDGE: u16 = 0x0040;
pub const ACC_INTERFACE: u16 = 0x0200;
pub const ACC_ABSTRACT: u16 = 0x0400;
pub const ACC_SYNTHETIC: u16 = 0x1000;

/// Everything about a class, borrowed from its bytes.
pub struct Full<'a> {
    pool: Pool<'a>,
    /// Java version it was compiled for, as the class file counts them: 65 is Java 21.
    pub major: u16,
    pub access: u16,
    pub name: &'a str,
    pub parent: Option<&'a str>,
    pub interfaces: Vec<&'a str>,
    pub fields: Vec<Member<'a>>,
    pub methods: Vec<Member<'a>>,
    pub annotations: Vec<Annotation>,
}

pub struct Member<'a> {
    pub access: u16,
    pub name: &'a str,
    pub desc: &'a str,
    /// Only read when asked for in [`Full::read`].
    pub annotations: Vec<Annotation>,
    pub code: Option<Code<'a>>,
}

#[derive(Clone)]
pub struct Code<'a> {
    bytes: &'a [u8],
    /// First and last instruction covered, and the class caught. `None` catches everything, for `finally`.
    pub handlers: Vec<(u16, u16, Option<&'a str>)>,
}

/// One instruction of interest, with its position in the code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op<'a> {
    Invoke(MemberRef<'a>, u8),
    Field(MemberRef<'a>, u8),
    New(&'a str),
    /// `checkcast`, `instanceof`, arrays and class literals.
    Type(&'a str),
    Const(Value<'a>),
    /// Goes somewhere else, always or sometimes.
    Jump {
        to: u32,
        always: bool,
    },
    /// Several targets at once; the furthest one is given.
    Switch {
        to: u32,
    },
    Return,
    Throw,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    Int(i32),
    /// The bits, so that values can be compared.
    Float(u32),
    Long(u64),
    Double(u64),
    Text(&'a str),
    Null,
}

impl<'a> Full<'a> {
    /// `deep` says whether the annotations of fields and methods are wanted, once the constants are
    /// known: few classes need them, and they are the slow part.
    pub fn read(bytes: &'a [u8], deep: impl Fn(&dyn Fn(&str) -> bool) -> bool) -> Option<Self> {
        let mut c = Cur { b: bytes, at: 0 };
        if c.u32()? != 0xCAFE_BABE {
            return None;
        }
        c.take(2)?;
        let major = c.u16()?;
        let pool = constants(&mut c)?;
        let deep = deep(&|s: &str| pool.0.iter().any(|e| matches!(e, Const::Utf8(b) if *b == s.as_bytes())));
        let access = c.u16()?;
        let name = pool.class(c.u16()?)?;
        let parent = pool.class(c.u16()?);
        let interfaces = (0..c.u16()?).map(|_| pool.class(c.u16()?)).collect::<Option<_>>()?;
        let fields = members(&mut c, &pool, deep)?;
        let methods = members(&mut c, &pool, deep)?;
        let annotations = annotations(&mut c, &pool)?;
        Some(Self { pool, major, access, name, parent, interfaces, fields, methods, annotations })
    }

    /// Classes the constants name, array types reduced to what they hold.
    pub fn classes(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.pool.0.iter().filter_map(|e| match e {
            Const::Ref(7, j) => self.pool.str(*j).and_then(element_type),
            _ => None,
        })
    }

    /// Fields and methods the constants name, also those only used through a method handle.
    pub fn members(&self) -> impl Iterator<Item = (u16, MemberRef<'a>)> + '_ {
        (0..self.pool.0.len()).filter_map(|i| Some((i as u16, self.pool.member(i as u16)?)))
    }

    /// The members behind the method handles: lambdas and `Type::method`.
    pub fn handles(&self) -> impl Iterator<Item = MemberRef<'a>> + '_ {
        self.pool.0.iter().filter_map(|e| match e {
            Const::Handle(i) => self.pool.member(*i),
            _ => None,
        })
    }

    /// Texts used as values.
    pub fn texts(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.pool.0.iter().filter_map(|e| match e {
            Const::Ref(8, j) => self.pool.str(*j),
            _ => None,
        })
    }

    /// Walk the instructions of a method. `None` when the code makes no sense.
    pub fn walk(&self, code: &Code<'a>, mut each: impl FnMut(u32, Op<'a>)) -> Option<()> {
        let b = code.bytes;
        let mut c = Cur { b, at: 0 };
        while c.at < b.len() {
            let pc = c.at;
            let op = c.u8()?;
            let jump = |d: i32| (pc as i64 + d as i64).clamp(0, u32::MAX as i64) as u32;
            let what = match op {
                0x01 => Op::Const(Value::Null),
                0x02..=0x08 => Op::Const(Value::Int(op as i32 - 3)),
                0x09 | 0x0a => Op::Const(Value::Long((op - 9) as u64)),
                0x0b..=0x0d => Op::Const(Value::Float(((op - 0x0b) as f32).to_bits())),
                0x0e | 0x0f => Op::Const(Value::Double(((op - 0x0e) as f64).to_bits())),
                0x10 => Op::Const(Value::Int(c.u8()? as i8 as i32)),
                0x11 => Op::Const(Value::Int(c.u16()? as i16 as i32)),
                0x12 => self.constant(c.u8()? as u16),
                0x13 | 0x14 => self.constant(c.u16()?),
                0x15..=0x19 | 0x36..=0x3a | 0xbc => {
                    c.take(1)?;
                    Op::Other
                }
                0x84 => {
                    c.take(2)?;
                    Op::Other
                }
                0x99..=0xa6 | 0xc6 | 0xc7 => Op::Jump { to: jump(c.u16()? as i16 as i32), always: false },
                0xa7 => Op::Jump { to: jump(c.u16()? as i16 as i32), always: true },
                0xa8 => Op::Jump { to: jump(c.u16()? as i16 as i32), always: false },
                0xa9 => {
                    c.take(1)?;
                    Op::Return
                }
                0xaa | 0xab => {
                    c.at = (pc + 4) & !3;
                    let mut far = jump(c.u32()? as i32);
                    let count = if op == 0xaa {
                        let (low, high) = (c.u32()? as i32 as i64, c.u32()? as i32 as i64);
                        (high - low + 1).max(0)
                    } else {
                        c.u32()? as i32 as i64
                    };
                    if count < 0 || count as usize > b.len() {
                        return None;
                    }
                    for _ in 0..count {
                        if op == 0xab {
                            c.take(4)?;
                        }
                        far = far.max(jump(c.u32()? as i32));
                    }
                    Op::Switch { to: far }
                }
                0xac..=0xb1 => Op::Return,
                0xb2..=0xb5 => Op::Field(self.pool.member(c.u16()?)?, op),
                0xb6..=0xb8 => Op::Invoke(self.pool.member(c.u16()?)?, op),
                0xb9 => {
                    let m = self.pool.member(c.u16()?)?;
                    c.take(2)?;
                    Op::Invoke(m, op)
                }
                0xba => {
                    c.take(4)?;
                    Op::Other
                }
                0xbb => Op::New(self.pool.class(c.u16()?)?),
                0xbd | 0xc0 | 0xc1 => Op::Type(self.pool.class(c.u16()?)?),
                0xbf => Op::Throw,
                0xc4 => {
                    let wide = c.u8()?;
                    c.take(if wide == 0x84 { 4 } else { 2 })?;
                    Op::Other
                }
                0xc5 => {
                    let t = self.pool.class(c.u16()?)?;
                    c.take(1)?;
                    Op::Type(t)
                }
                0xc8 => Op::Jump { to: jump(c.u32()? as i32), always: true },
                0xc9 => Op::Jump { to: jump(c.u32()? as i32), always: false },
                0xca.. => return None,
                _ => Op::Other,
            };
            each(pc as u32, what);
        }
        Some(())
    }

    fn constant(&self, i: u16) -> Op<'a> {
        match self.pool.0.get(i as usize) {
            Some(Const::Int(v)) => Op::Const(Value::Int(*v)),
            Some(Const::Float(v)) => Op::Const(Value::Float(*v)),
            Some(Const::Wide(5, v)) => Op::Const(Value::Long(*v)),
            Some(Const::Wide(_, v)) => Op::Const(Value::Double(*v)),
            Some(Const::Ref(8, j)) => self.pool.str(*j).map_or(Op::Other, |s| Op::Const(Value::Text(s))),
            Some(Const::Ref(7, j)) => self.pool.str(*j).map_or(Op::Other, Op::Type),
            _ => Op::Other,
        }
    }
}

/// `a/B` from `a/B` and from `[[La/B;`; nothing for arrays of numbers.
pub fn element_type(s: &str) -> Option<&str> {
    if !s.starts_with('[') {
        return Some(s);
    }
    s.trim_start_matches('[').strip_prefix('L')?.strip_suffix(';')
}

fn members<'a>(c: &mut Cur<'a>, pool: &Pool<'a>, deep: bool) -> Option<Vec<Member<'a>>> {
    let count = c.u16()?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let access = c.u16()?;
        let (name, desc) = (pool.str(c.u16()?)?, pool.str(c.u16()?)?);
        let mut m = Member { access, name, desc, annotations: vec![], code: None };
        for _ in 0..c.u16()? {
            let kind = c.u16()?;
            let len = c.u32()? as usize;
            let body = c.take(len)?;
            match pool.0.get(kind as usize) {
                Some(Const::Utf8(b"Code")) => m.code = Some(code(body, pool)?),
                Some(Const::Utf8(b"RuntimeInvisibleAnnotations" | b"RuntimeVisibleAnnotations")) if deep => {
                    let mut a = Cur { b: body, at: 0 };
                    for _ in 0..a.u16()? {
                        m.annotations.push(annotation(&mut a, pool, 0)?);
                    }
                }
                _ => {}
            }
        }
        out.push(m);
    }
    Some(out)
}

fn code<'a>(body: &'a [u8], pool: &Pool<'a>) -> Option<Code<'a>> {
    let mut c = Cur { b: body, at: 0 };
    c.take(4)?;
    let len = c.u32()? as usize;
    let bytes = c.take(len)?;
    let mut handlers = Vec::new();
    for _ in 0..c.u16()? {
        let (from, to) = (c.u16()?, c.u16()?);
        c.take(2)?;
        handlers.push((from, to, pool.class(c.u16()?)));
    }
    Some(Code { bytes, handlers })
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
                Element::Number(..) | Element::Other => unreachable!(),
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
