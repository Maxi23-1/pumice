//! A small reader for Java Flight Recorder files (format 2.x).
//!
//! A file is a list of chunks. Each has a header, events, constant pools ("checkpoints") and one
//! metadata event that describes the layout of every type. Only the events listed in [`WANTED`]
//! are decoded; the rest are skipped by size, so a 60 MB recording takes well under a second.
//!
//! The recorder flushes once per second, so the file of a game that was killed is readable up to
//! that point even though its last chunk was never closed.

use pumice_base::prelude::*;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

pub const FPS: &str = "minecraft.ClientFps";
pub const TICK: &str = "minecraft.ServerTickTime";
pub const HEAP: &str = "jdk.GCHeapSummary";
pub const GC: &str = "jdk.GarbageCollection";
pub const CPU: &str = "jdk.CPULoad";
const WANTED: [&str; 5] = [FPS, TICK, HEAP, GC, CPU];

const HEADER: usize = 68;
const MAX_CHUNK: u64 = 512 * 1024 * 1024;
const MAX_DEPTH: u8 = 16;

#[derive(Debug, Clone, PartialEq)]
enum Val {
    Null,
    Int(i64),
    Num(f64),
    Str(String),
    /// Reference into the constant pool of a type.
    Ref(i64, i64),
    Obj(Vec<(Arc<str>, Val)>),
    List(Vec<Val>),
}

impl Val {
    fn get(&self, path: &str) -> Option<&Val> {
        path.split('.').try_fold(self, |v, k| match v {
            Val::Obj(f) => f.iter().find(|(n, _)| &**n == k).map(|(_, v)| v),
            _ => None,
        })
    }
    fn num(&self, path: &str) -> Option<f64> {
        match self.get(path)? {
            Val::Int(i) => Some(*i as f64),
            Val::Num(n) => Some(*n),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sample {
    /// Milliseconds since the epoch.
    pub t: i64,
    pub v: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    /// Frames per second, one sample per second. Needs Minecraft 1.21.11 or later.
    pub fps: Vec<Sample>,
    /// Average server tick, in milliseconds.
    pub tick_ms: Vec<Sample>,
    /// Memory in use after each cleaning, in bytes.
    pub heap_after_gc: Vec<Sample>,
    /// Longest stop of each collection, in milliseconds.
    pub gc_pause_ms: Vec<Sample>,
    /// Share of the whole machine used by the game, 0 to 100.
    pub cpu_pct: Vec<Sample>,
}

struct Cursor<'a> {
    b: &'a [u8],
    p: usize,
}

fn cut() -> Error {
    Error::corrupt("The recording is cut short or damaged")
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Result<u8> {
        let v = *self.b.get(self.p).ok_or_else(cut)?;
        self.p += 1;
        Ok(v)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).ok_or_else(cut)?;
        let v = self.b.get(self.p..end).ok_or_else(cut)?;
        self.p = end;
        Ok(v)
    }
    /// LEB128 of at most nine bytes; the ninth holds eight bits.
    fn var(&mut self) -> Result<i64> {
        let mut out = 0u64;
        for i in 0..9 {
            let b = self.u8()? as u64;
            if i == 8 {
                return Ok((out | b << 56) as i64);
            }
            out |= (b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                break;
            }
        }
        Ok(out as i64)
    }
    /// A length read from the file, checked against what is left so that it cannot be used to
    /// reserve absurd amounts of memory.
    fn len(&mut self) -> Result<usize> {
        let n = self.var()?;
        if n < 0 || n as u64 > (self.b.len() - self.p) as u64 { Err(cut()) } else { Ok(n as usize) }
    }
    fn string(&mut self) -> Result<Val> {
        Ok(match self.u8()? {
            0 => Val::Null,
            1 => Val::Str(String::new()),
            2 => Val::Ref(-1, self.var()?),
            3 => {
                let n = self.len()?;
                Val::Str(String::from_utf8_lossy(self.take(n)?).into_owned())
            }
            4 => {
                let n = self.len()?;
                let units = (0..n).map(|_| Ok(self.var()? as u16)).collect::<Result<Vec<_>>>()?;
                Val::Str(String::from_utf16_lossy(&units))
            }
            5 => {
                let n = self.len()?;
                Val::Str(self.take(n)?.iter().map(|b| *b as char).collect())
            }
            _ => return Err(cut()),
        })
    }
}

#[derive(Debug, Default, Clone)]
struct Field {
    name: Arc<str>,
    type_id: i64,
    pool: bool,
    array: bool,
}

#[derive(Debug, Default, Clone)]
struct Type {
    name: String,
    fields: Vec<Field>,
}

type Types = HashMap<i64, Type>;
type Pools = HashMap<(i64, i64), Val>;

struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
}

fn metadata(chunk: &[u8], at: usize) -> Result<Types> {
    let mut c = Cursor { b: chunk, p: at };
    // size, type, start, duration, id
    for _ in 0..5 {
        c.var()?;
    }
    let n = c.len()?;
    let strings: Vec<String> = (0..n)
        .map(|_| {
            Ok(match c.string()? {
                Val::Str(s) => s,
                _ => String::new(),
            })
        })
        .collect::<Result<_>>()?;
    fn node(c: &mut Cursor, s: &[String], depth: u8) -> Result<Node> {
        if depth > MAX_DEPTH {
            return Err(cut());
        }
        let text = |i: i64| s.get(i as usize).cloned().ok_or_else(cut);
        let name = text(c.var()?)?;
        let n = c.len()?;
        let attrs = (0..n).map(|_| Ok((text(c.var()?)?, text(c.var()?)?))).collect::<Result<_>>()?;
        let n = c.len()?;
        let children = (0..n).map(|_| node(c, s, depth + 1)).collect::<Result<_>>()?;
        Ok(Node { name, attrs, children })
    }
    let root = node(&mut c, &strings, 0)?;
    let mut types = Types::new();
    let classes = root.children.iter().filter(|n| n.name == "metadata").flat_map(|n| &n.children).filter(|n| n.name == "class");
    for k in classes {
        let Some(id) = k.attr("id").and_then(|v| v.parse().ok()) else { continue };
        let fields = k
            .children
            .iter()
            .filter(|f| f.name == "field")
            .filter_map(|f| {
                Some(Field {
                    name: f.attr("name")?.into(),
                    type_id: f.attr("class")?.parse().ok()?,
                    pool: f.attr("constantPool") == Some("true"),
                    array: f.attr("dimension").is_some_and(|d| d != "0"),
                })
            })
            .collect();
        types.insert(id, Type { name: k.attr("name").unwrap_or_default().into(), fields });
    }
    Ok(types)
}

fn value(c: &mut Cursor, types: &Types, id: i64, depth: u8) -> Result<Val> {
    if depth > MAX_DEPTH {
        return Err(cut());
    }
    let t = types.get(&id).ok_or_else(cut)?;
    Ok(match t.name.as_str() {
        "boolean" | "byte" => Val::Int(c.u8()? as i64),
        "short" | "char" | "int" | "long" => Val::Int(c.var()?),
        "float" => Val::Num(f32::from_be_bytes(c.take(4)?.try_into().map_err(|_| cut())?) as f64),
        "double" => Val::Num(f64::from_be_bytes(c.take(8)?.try_into().map_err(|_| cut())?)),
        "java.lang.String" => c.string()?,
        _ => {
            let mut out = Vec::with_capacity(t.fields.len());
            for f in &t.fields {
                out.push((f.name.clone(), field(c, types, f, depth)?));
            }
            Val::Obj(out)
        }
    })
}

fn field(c: &mut Cursor, types: &Types, f: &Field, depth: u8) -> Result<Val> {
    let one = |c: &mut Cursor| if f.pool { Ok(Val::Ref(f.type_id, c.var()?)) } else { value(c, types, f.type_id, depth + 1) };
    if f.array {
        let n = c.len()?;
        Ok(Val::List((0..n).map(|_| one(c)).collect::<Result<_>>()?))
    } else {
        one(c)
    }
}

/// Only the collector's own enumerations are needed to understand the events we read.
fn pools(chunk: &[u8], mut at: usize, types: &Types) -> Pools {
    let mut out = Pools::new();
    let mut seen = std::collections::HashSet::new();
    while at >= HEADER && at < chunk.len() && seen.insert(at) {
        let mut c = Cursor { b: chunk, p: at };
        let mut read = || -> Result<i64> {
            for _ in 0..4 {
                c.var()?;
            }
            let delta = c.var()?;
            c.u8()?;
            for _ in 0..c.var()? {
                let id = c.var()?;
                let keep = types.get(&id).is_some_and(|t| t.name.starts_with("jdk.types.GC") || t.name == "jdk.types.G1YCType");
                for _ in 0..c.len()? {
                    let key = c.var()?;
                    let v = value(&mut c, types, id, 0)?;
                    if keep {
                        out.insert((id, key), v);
                    }
                }
            }
            Ok(delta)
        };
        match read() {
            // Deltas are relative and point backwards.
            Ok(d) if d != 0 => match (at as i64).checked_add(d).and_then(|a| usize::try_from(a).ok()) {
                Some(a) => at = a,
                None => break,
            },
            _ => break,
        }
    }
    out
}

fn be(b: &[u8], at: usize) -> i64 {
    b.get(at..at + 8).and_then(|s| s.try_into().ok()).map(i64::from_be_bytes).unwrap_or(0)
}

fn chunk(b: &[u8], out: &mut Recording) -> Result<()> {
    let (cp, meta, start_nanos, start_ticks, hz) = (be(b, 16), be(b, 24), be(b, 32), be(b, 48), be(b, 56).max(1));
    let compressed = b.get(64..68).and_then(|s| s.try_into().ok()).map(i32::from_be_bytes).unwrap_or(1) & 1 == 1;
    if !compressed {
        return Err(Error::unsupported("This recording does not use compressed integers"));
    }
    let types = metadata(b, usize::try_from(meta).ok().filter(|m| *m >= HEADER).ok_or_else(cut)?)?;
    let wanted: HashMap<i64, &'static str> =
        types.iter().filter_map(|(id, t)| Some((*id, *WANTED.iter().find(|w| **w == t.name)?))).collect();
    let pools = pools(b, usize::try_from(cp).unwrap_or(0), &types);
    let nanos = |ticks: f64| ticks / hz as f64 * 1e9;
    let time = |ticks: i64| (start_nanos + nanos((ticks - start_ticks) as f64) as i64) / 1_000_000;
    let mut p = HEADER;
    while p < b.len() {
        let mut c = Cursor { b, p };
        let Ok(size) = c.var() else { break };
        // A zero size marks space that was reserved and never written.
        if size <= 0 || size as usize > b.len() - p {
            break;
        }
        let end = p + size as usize;
        if let Ok(id) = c.var()
            && let Some(kind) = wanted.get(&id)
            && let Ok(v) = value(&mut c, &types, id, 0)
            && let Some(Val::Int(start)) = v.get("startTime")
        {
            let t = time(*start);
            match *kind {
                FPS => out.fps.extend(v.num("fps").map(|v| Sample { t, v })),
                TICK => out.tick_ms.extend(v.num("averageTickDuration").map(|n| Sample { t, v: n / 1e6 })),
                CPU => {
                    if let (Some(a), Some(b)) = (v.num("jvmUser"), v.num("jvmSystem")) {
                        out.cpu_pct.push(Sample { t, v: (a + b) * 100.0 });
                    }
                }
                HEAP => {
                    let after = match v.get("when") {
                        Some(Val::Ref(t, k)) => match pools.get(&(*t, *k)).and_then(|v| v.get("when")) {
                            Some(Val::Str(s)) => s == "After GC",
                            // `Before GC` is 0 and `After GC` is 1 in every JDK.
                            _ => *k == 1,
                        },
                        _ => false,
                    };
                    if after {
                        out.heap_after_gc.extend(v.num("heapUsed").map(|v| Sample { t, v }));
                    }
                }
                GC => out.gc_pause_ms.extend(v.num("longestPause").map(|n| Sample { t, v: nanos(n) / 1e6 })),
                _ => {}
            }
        }
        p = end;
    }
    Ok(())
}

/// Read every chunk of a recording. Damage in one chunk does not lose the others.
pub fn read<R: Read + Seek>(mut r: R) -> Result<Recording> {
    let len = r.seek(SeekFrom::End(0))?;
    let mut out = Recording::default();
    let mut at = 0u64;
    let mut problem = None;
    let mut good = 0;
    let mut buf = Vec::new();
    while at + HEADER as u64 <= len {
        let mut head = [0u8; HEADER];
        r.seek(SeekFrom::Start(at))?;
        r.read_exact(&mut head)?;
        if &head[..4] != b"FLR\0" {
            if at == 0 {
                return Err(Error::corrupt("This is not a Java Flight Recorder file"));
            }
            break;
        }
        let major = u16::from_be_bytes([head[4], head[5]]);
        if major != 2 {
            return Err(Error::unsupported(format!("Flight Recorder format {major} is not supported")));
        }
        // The size is zero or stale while the chunk is still being written.
        let left = len - at;
        let declared = be(&head, 8);
        let mut size = if declared >= HEADER as i64 && declared as u64 <= left { declared as u64 } else { left };
        if size < left {
            // The next chunk must start right after; otherwise this one was not closed.
            let mut magic = [0u8; 4];
            r.seek(SeekFrom::Start(at + size))?;
            if r.read_exact(&mut magic).is_err() || &magic != b"FLR\0" {
                size = left;
            }
        }
        if size > MAX_CHUNK {
            return Err(Error::unsupported("The recording is too large"));
        }
        r.seek(SeekFrom::Start(at))?;
        buf.clear();
        (&mut r).take(size).read_to_end(&mut buf)?;
        match chunk(&buf, &mut out) {
            Ok(()) => good += 1,
            Err(e) => problem = Some(e),
        }
        at += size;
    }
    match problem {
        Some(e) if good == 0 => Err(e),
        _ => {
            for s in [&mut out.fps, &mut out.tick_ms, &mut out.heap_after_gc, &mut out.gc_pause_ms, &mut out.cpu_pct] {
                s.sort_by_key(|s| s.t);
            }
            Ok(out)
        }
    }
}

pub fn read_file(path: &Path) -> Result<Recording> {
    read(std::fs::File::open(path)?).with_ctx(|| format!("Reading {}", path.file_name().unwrap_or_default().to_string_lossy()))
}

#[cfg(test)]
mod tests;
