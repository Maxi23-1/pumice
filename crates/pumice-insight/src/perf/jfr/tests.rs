use super::*;
use std::io::Cursor as IoCursor;

/// Builds a recording with the documented layout, enough of it to exercise the reader.
#[derive(Default)]
struct Maker {
    strings: Vec<String>,
}

fn var(out: &mut Vec<u8>, v: i64) {
    let mut v = v as u64;
    for i in 0..9 {
        if i == 8 {
            out.push(v as u8);
            return;
        }
        if v < 0x80 {
            out.push(v as u8);
            return;
        }
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
}

/// Real writers pad the size to four bytes; the reader must not care.
fn event(id: i64, body: &[u8]) -> Vec<u8> {
    let mut rest = vec![];
    var(&mut rest, id);
    rest.extend_from_slice(body);
    let n = rest.len() + 4;
    let mut out = vec![(n & 0x7f) as u8 | 0x80, (n >> 7 & 0x7f) as u8 | 0x80, (n >> 14 & 0x7f) as u8 | 0x80, (n >> 21) as u8];
    out.extend(rest);
    out
}

impl Maker {
    fn s(&mut self, s: &str) -> i64 {
        if let Some(i) = self.strings.iter().position(|x| x == s) {
            return i as i64;
        }
        self.strings.push(s.into());
        self.strings.len() as i64 - 1
    }

    fn node(&mut self, out: &mut Vec<u8>, name: &str, attrs: &[(&str, &str)], children: Vec<Vec<u8>>) {
        let n = self.s(name);
        var(out, n);
        var(out, attrs.len() as i64);
        for (k, v) in attrs {
            let (k, v) = (self.s(k), self.s(v));
            var(out, k);
            var(out, v);
        }
        var(out, children.len() as i64);
        children.iter().for_each(|c| out.extend(c));
    }

    /// `fields` are `(name, type id, constant pool)`.
    fn class(&mut self, name: &str, id: i64, fields: &[(&str, i64, bool)]) -> Vec<u8> {
        let kids = fields
            .iter()
            .map(|(n, t, pool)| {
                let mut b = vec![];
                let t = t.to_string();
                let mut a = vec![("name", *n), ("class", t.as_str())];
                if *pool {
                    a.push(("constantPool", "true"));
                }
                self.node(&mut b, "field", &a, vec![]);
                b
            })
            .collect();
        let mut out = vec![];
        self.node(&mut out, "class", &[("name", name), ("id", &id.to_string())], kids);
        out
    }

    fn chunk(mut self, start_ms: i64, fps: &[i64], closed: bool) -> Vec<u8> {
        let classes = vec![
            self.class("long", 4, &[]),
            self.class("int", 5, &[]),
            self.class("float", 6, &[]),
            self.class("java.lang.String", 7, &[]),
            self.class("jdk.types.GCWhen", 20, &[("when", 7, false)]),
            self.class("jdk.types.VirtualSpace", 21, &[("start", 4, false), ("committedSize", 4, false)]),
            self.class(FPS, 100, &[("startTime", 4, false), ("eventThread", 4, true), ("fps", 5, false)]),
            self.class(
                HEAP,
                101,
                &[("startTime", 4, false), ("gcId", 5, false), ("when", 20, true), ("heapSpace", 21, false), ("heapUsed", 4, false)],
            ),
            self.class(GC, 102, &[("startTime", 4, false), ("duration", 4, false), ("longestPause", 4, false)]),
            self.class(CPU, 103, &[("startTime", 4, false), ("jvmUser", 6, false), ("jvmSystem", 6, false), ("machineTotal", 6, false)]),
            self.class("jdk.Unknown", 104, &[("startTime", 4, false)]),
        ];
        let mut root = vec![];
        let mut md = vec![];
        self.node(&mut md, "metadata", &[], classes);
        self.node(&mut root, "root", &[], vec![md]);

        // One tick is a microsecond.
        let tick = |ms: i64| 5_000_000 + ms * 1000;
        let mut b = vec![0u8; HEADER];
        for (i, f) in fps.iter().enumerate() {
            let mut e = vec![];
            var(&mut e, tick(i as i64 * 1000));
            var(&mut e, 3);
            var(&mut e, *f);
            b.extend(event(100, &e));
            b.extend(event(104, &[0xff; 40]));
        }
        for (when, used) in [(8, 900i64), (9, 300)] {
            let mut e = vec![];
            for v in [tick(500), 1, when, 0x7f00_0000_0000, 4096, used << 20] {
                var(&mut e, v);
            }
            b.extend(event(101, &e));
        }
        let mut e = vec![];
        for v in [tick(500), 7000, 4500] {
            var(&mut e, v);
        }
        b.extend(event(102, &e));
        let mut e = vec![];
        var(&mut e, tick(900));
        for f in [0.25f32, 0.05, 0.5] {
            e.extend(f.to_be_bytes());
        }
        b.extend(event(103, &e));

        let old_cp = b.len();
        // Two linked checkpoints: the newer one points back to the older one.
        let pool = |delta: i64, key: i64, text: &str, latin: bool| {
            let mut e = vec![];
            for v in [0, 0, delta] {
                var(&mut e, v);
            }
            e.push(1);
            var(&mut e, 1);
            var(&mut e, 20);
            var(&mut e, 1);
            var(&mut e, key);
            e.push(if latin { 5 } else { 3 });
            var(&mut e, text.len() as i64);
            e.extend(text.bytes());
            event(1, &e)
        };
        b.extend(pool(0, 8, "Before GC", true));
        let cp = b.len();
        b.extend(pool(old_cp as i64 - cp as i64, 9, "After GC", false));
        let meta = b.len();
        let mut e = vec![];
        for v in [0, 0, 1] {
            var(&mut e, v);
        }
        var(&mut e, self.strings.len() as i64);
        for s in &self.strings {
            e.push(3);
            var(&mut e, s.len() as i64);
            e.extend(s.bytes());
        }
        e.extend(root);
        b.extend(event(0, &e));

        let size = if closed { b.len() as i64 } else { 0 };
        b[..4].copy_from_slice(b"FLR\0");
        b[4..8].copy_from_slice(&[0, 2, 0, 1]);
        for (at, v) in
            [(8, size), (16, cp as i64), (24, meta as i64), (32, start_ms * 1_000_000), (40, 0), (48, 5_000_000), (56, 1_000_000)]
        {
            b[at..at + 8].copy_from_slice(&v.to_be_bytes());
        }
        b[64..68].copy_from_slice(&1i32.to_be_bytes());
        b
    }
}

#[test]
fn reads_a_synthetic_recording() {
    let mut file = Maker::default().chunk(1_700_000_000_000, &[60, 144, 1000], true);
    file.extend(Maker::default().chunk(1_700_000_010_000, &[30], false));
    let r = read(IoCursor::new(&file)).unwrap();
    assert_eq!(r.fps.iter().map(|s| s.v).collect::<Vec<_>>(), [60.0, 144.0, 1000.0, 30.0]);
    assert_eq!(r.fps[2].t, 1_700_000_002_000);
    assert_eq!(r.fps[3].t, 1_700_000_010_000);
    // Only the summaries taken after cleaning.
    assert_eq!(r.heap_after_gc.iter().map(|s| s.v).collect::<Vec<_>>(), [314572800.0; 2]);
    assert_eq!(r.gc_pause_ms[0].v, 4.5);
    assert!((r.cpu_pct[0].v - 30.0).abs() < 0.001);
}

#[test]
fn damage_never_panics() {
    let good = Maker::default().chunk(1_700_000_000_000, &[60, 61, 62], true);
    assert!(read(IoCursor::new(b"PK\x03\x04".repeat(40))).is_err());
    assert_eq!(read(IoCursor::new(b"")).unwrap(), Recording::default());
    for cut in (0..good.len()).step_by(7) {
        let _ = read(IoCursor::new(&good[..cut]));
    }
    let mut seed = 12345u32;
    for _ in 0..3000 {
        let mut bad = good.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = 68 + seed as usize % (bad.len() - 68);
            bad[i] = (seed >> 16) as u8;
        }
        let _ = read(IoCursor::new(&bad));
    }
}

/// Runs the JVM of this machine with the options the launcher passes. The program defines events
/// with the same names and fields as Minecraft.
#[test]
#[ignore = "needs a JDK 21 or later"]
fn live_jfr() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(dir.path());
    let game = ctx.paths.game_dir("demo");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(
        game.join("Demo.java"),
        r#"
import jdk.jfr.*;
public class Demo {
    @Name("minecraft.ClientFps") @Label("Client fps") @Category({"Minecraft", "Ticking"}) @StackTrace(false) @Period("1 s")
    static class ClientFps extends Event { @Name("fps") @Label("Client fps") public final int fps; ClientFps(int f) { fps = f; } }
    @Name("minecraft.PacketSent") @StackTrace(false)
    static class PacketSent extends Event { @Name("bytes") public int bytes = 1; }
    static volatile Object sink;
    public static void main(String[] a) throws Exception {
        FlightRecorder.addPeriodicEvent(ClientFps.class, () -> new ClientFps(144).commit());
        long end = System.currentTimeMillis() + 4500;
        while (System.currentTimeMillis() < end) { sink = new byte[1 << 20]; new PacketSent().commit(); Thread.sleep(1); }
        System.gc();
        if (a.length > 0) Runtime.getRuntime().halt(3);
    }
}
"#,
    )
    .unwrap();
    // The second run dies like a killed game: the recorder has no chance to write its final file.
    let runs: Vec<_> = [("ok", false), ("killed", true)]
        .into_iter()
        .map(|(session, die)| {
            let mut cmd = std::process::Command::new("java");
            cmd.current_dir(&game).args(super::super::jvm_args(&ctx, "demo", session, 25, true).unwrap()).args(["-Xmx64m", "Demo.java"]);
            if die {
                cmd.arg("die");
            }
            (session, cmd.spawn().unwrap())
        })
        .collect();
    for (session, mut child) in runs {
        child.wait().unwrap();
        let run = super::super::run_dir(&ctx, "demo", session);
        let r = super::super::load_recording(&run).unwrap().expect(session);
        assert!(r.fps.len() >= 2, "{session}: {r:?}");
        assert!(r.fps.iter().all(|s| s.v == 144.0));
        assert!((now_ms() - r.fps[0].t).abs() < 60_000, "{session}: times are wrong");
        assert!(!r.heap_after_gc.is_empty() && !r.gc_pause_ms.is_empty(), "{session}: {r:?}");
        assert!(r.heap_after_gc.iter().all(|s| s.v > 0.0 && s.v < 65e6));
        let g = super::super::gclog::parse(std::fs::File::open(run.join("gc.log")).unwrap()).unwrap();
        assert!(g.pauses > 0 && g.after_gc_mb.is_some() && g.heap_max_mb == Some(64.0), "{g:?}");
        if session == "ok" {
            let size = std::fs::metadata(run.join("rec.jfr")).unwrap().len();
            assert!(size < 1_000_000, "the settings file let too many events through: {size}");
        }
    }
}
