//! One QuickJS runtime on its own thread. The engine has no I/O of any kind: the only ways out are
//! the three functions given to `prelude.js`, and those end in [`Host`], which checks permissions.

use crate::host::Host;
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use rquickjs::context::EvalOptions;
use rquickjs::{CatchResultExt, Context, Ctx as Js, Function, Persistent, Promise, Runtime};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const PRELUDE: &str = include_str!("prelude.js");

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Heap of the engine.
    pub memory: usize,
    pub stack: usize,
    /// Longest uninterrupted stretch of JavaScript.
    pub turn: Duration,
    /// Longest wait for the answer of a command, panel or source.
    pub call: Duration,
    /// A runtime without timers or listeners is stopped after this long without work.
    pub idle: Duration,
    /// Requests to the launcher that may be waiting at once.
    pub in_flight: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: 48 * 1024 * 1024,
            stack: 512 * 1024,
            turn: Duration::from_secs(2),
            call: Duration::from_secs(30),
            idle: Duration::from_secs(120),
            in_flight: 64,
        }
    }
}

/// Events waiting for a plugin beyond this are dropped, so a slow plugin cannot eat memory.
const MAX_QUEUE: usize = 512;
const MAX_TIMERS: usize = 256;
const MIN_INTERVAL: Duration = Duration::from_millis(50);
/// Longest wait for the main script, top-level awaits included.
const START: Duration = Duration::from_secs(10);

enum Msg {
    Settle { id: u64, result: Result<String> },
    Event { name: &'static str, payload: Arc<str> },
    Invoke { call: Value, reply: oneshot::Sender<Result<Value>> },
    Memory(oneshot::Sender<u64>),
    Stop,
}

/// Why a runtime ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    Idle,
    Stopped,
    /// Broke a limit or failed to start.
    Fatal(String),
}

pub struct Handle {
    tx: mpsc::Sender<Msg>,
    stop: Arc<AtomicBool>,
    dead: Arc<AtomicBool>,
    queued: Arc<AtomicUsize>,
    limits: Limits,
    pub host: Arc<Host>,
}

impl Handle {
    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    /// Interrupts running JavaScript and closes every door at once.
    pub fn stop(&self) {
        self.host.close();
        self.stop.store(true, Ordering::Release);
        let _ = self.tx.send(Msg::Stop);
    }

    pub fn event(&self, name: &'static str, payload: Arc<str>) {
        if !self.host.listens(name) || self.is_dead() {
            return;
        }
        if self.queued.fetch_add(1, Ordering::AcqRel) >= MAX_QUEUE {
            self.queued.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let _ = self.tx.send(Msg::Event { name, payload });
    }

    /// Always delivered: `pumice.settings.get()` depends on it, listener or not.
    pub fn settings_changed(&self, payload: Arc<str>) {
        self.queued.fetch_add(1, Ordering::AcqRel);
        let _ = self.tx.send(Msg::Event { name: "settings", payload });
    }

    /// Run a registered handler and wait for its result.
    pub async fn invoke(&self, call: Value) -> Result<Value> {
        let gone = || Error::external(format!("The plugin \"{}\" stopped working", self.host.name)).hint("Its log has more details.");
        let (reply, rx) = oneshot::channel();
        self.tx.send(Msg::Invoke { call, reply }).map_err(|_| gone())?;
        match tokio::time::timeout(self.limits.call, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(gone()),
            Err(_) => Err(Error::external(format!("The plugin \"{}\" did not answer in time", self.host.name))),
        }
    }

    /// Bytes used by the engine.
    pub async fn memory(&self) -> Option<u64> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(Msg::Memory(tx)).ok()?;
        tokio::time::timeout(Duration::from_millis(300), rx).await.ok()?.ok()
    }
}

/// Start a runtime and wait until the main script has run. `on_exit` is called once, on the
/// plugin's thread, whenever it ends after a successful start.
pub async fn start(
    host: Arc<Host>,
    code: String,
    boot: Value,
    limits: Limits,
    on_exit: impl FnOnce(Exit) + Send + 'static,
) -> Result<Handle> {
    let (tx, rx) = mpsc::channel();
    let handle = Handle { tx: tx.clone(), stop: Arc::default(), dead: Arc::default(), queued: Arc::default(), limits, host: host.clone() };
    let (ready_tx, ready_rx) = oneshot::channel();
    let worker = Worker {
        host: host.clone(),
        tx,
        stop: handle.stop.clone(),
        queued: handle.queued.clone(),
        limits,
        tokio: tokio::runtime::Handle::current(),
    };
    let dead = handle.dead.clone();
    std::thread::Builder::new()
        .name(format!("plugin {}", host.id))
        // Reserved, not committed: pages are only used when touched.
        .stack_size(limits.stack + 1536 * 1024)
        .spawn(move || {
            let mut ready = Some(ready_tx);
            let exit = worker.run(rx, &code, &boot.to_string(), &mut ready);
            worker.host.close();
            dead.store(true, Ordering::Release);
            match (ready.take(), exit) {
                // It never got ready: whoever is starting it gets the reason instead.
                (Some(ready), exit) => {
                    let why = match exit {
                        Exit::Fatal(why) => why,
                        _ => "it was stopped while starting".into(),
                    };
                    let _ = ready.send(Err(Error::external(why)));
                }
                (None, exit) => on_exit(exit),
            }
        })
        .ctx("Starting a thread for the plugin")?;
    let started = tokio::time::timeout(limits.call.min(START), ready_rx).await;
    match started {
        Ok(Ok(Ok(()))) => Ok(handle),
        Ok(Ok(Err(e))) => Err(e.context(format!("The plugin \"{}\" could not start", host.name))),
        Ok(Err(_)) => Err(Error::external(format!("The plugin \"{}\" could not start", host.name))),
        Err(_) => {
            handle.stop();
            Err(Error::external(format!("The plugin \"{}\" took too long to start", host.name)))
        }
    }
}

struct Timer {
    id: u64,
    every: Option<Duration>,
}

/// State shared by the host functions, all on the plugin's thread.
#[derive(Default)]
struct Shared {
    /// Ordered by due time; the counter keeps timers with the same time apart.
    timers: BTreeMap<(Instant, u64), Timer>,
    replies: HashMap<u64, oneshot::Sender<Result<Value>>>,
    /// Outcome of the main script.
    main: Option<std::result::Result<(), String>>,
    jobs: Vec<tokio::task::AbortHandle>,
    counter: u64,
    rejection: Option<String>,
}

struct Worker {
    host: Arc<Host>,
    tx: mpsc::Sender<Msg>,
    stop: Arc<AtomicBool>,
    queued: Arc<AtomicUsize>,
    limits: Limits,
    tokio: tokio::runtime::Handle,
}

/// Milliseconds since `epoch` when the current turn has to end; 0 when no script is running.
struct Deadline {
    epoch: Instant,
    at: AtomicU64,
    broken: AtomicBool,
}

impl Deadline {
    fn arm(&self, turn: Duration) {
        self.at.store((self.epoch.elapsed() + turn).as_millis() as u64, Ordering::Relaxed);
    }
    fn disarm(&self) {
        self.at.store(0, Ordering::Relaxed);
    }
    fn passed(&self) -> bool {
        let at = self.at.load(Ordering::Relaxed);
        let over = at != 0 && self.epoch.elapsed().as_millis() as u64 >= at;
        if over {
            self.broken.store(true, Ordering::Relaxed);
        }
        over
    }
}

type Dispatch = Persistent<Function<'static>>;

/// The engine with everything a turn needs. Fields drop in this order, runtime last.
struct Engine<'w> {
    worker: &'w Worker,
    dispatch: Dispatch,
    js: Context,
    rt: Runtime,
    deadline: Arc<Deadline>,
    shared: Rc<RefCell<Shared>>,
}

impl Worker {
    fn run(&self, rx: mpsc::Receiver<Msg>, code: &str, boot: &str, ready: &mut Option<oneshot::Sender<Result<()>>>) -> Exit {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let exit = self.session(rx, code, boot, ready, &shared);
        for j in &shared.borrow().jobs {
            j.abort();
        }
        exit
    }

    fn session(
        &self,
        rx: mpsc::Receiver<Msg>,
        code: &str,
        boot: &str,
        ready: &mut Option<oneshot::Sender<Result<()>>>,
        shared: &Rc<RefCell<Shared>>,
    ) -> Exit {
        let engine = |e: rquickjs::Error| Exit::Fatal(format!("the script engine failed: {e}"));
        let rt = match Runtime::new() {
            Ok(rt) => rt,
            Err(e) => return engine(e),
        };
        rt.set_memory_limit(self.limits.memory);
        rt.set_max_stack_size(self.limits.stack);
        rt.set_gc_threshold(1024 * 1024);
        let deadline = Arc::new(Deadline { epoch: Instant::now(), at: AtomicU64::new(0), broken: AtomicBool::new(false) });
        let (d, stop) = (deadline.clone(), self.stop.clone());
        // The engine calls this every few thousand steps, regular expressions included, and the
        // resulting exception cannot be caught by the script.
        rt.set_interrupt_handler(Some(Box::new(move || stop.load(Ordering::Relaxed) || d.passed())));
        let s = shared.clone();
        rt.set_host_promise_rejection_tracker(Some(Box::new(move |_, _, reason, handled| {
            s.borrow_mut().rejection = (!handled).then(|| describe(&reason));
        })));
        let js = match Context::full(&rt) {
            Ok(js) => js,
            Err(e) => return engine(e),
        };
        let dispatch = match js.with(|js| self.install(&js, boot, shared).catch(&js).map_err(|e| e.to_string())) {
            Ok(d) => d,
            Err(e) => return Exit::Fatal(e),
        };

        let engine = Engine { worker: self, dispatch, js, rt, deadline, shared: shared.clone() };
        let main = engine.turn(|js| {
            let mut o = EvalOptions::default();
            o.filename = Some("main.js".into());
            // Top-level await works, and the script does not have to be a module.
            o.promise = true;
            let p: Promise = match js.eval_with_options(code, o).catch(js) {
                Ok(p) => p,
                // A syntax error: there is no promise that could report it.
                Err(e) => {
                    engine.shared.borrow_mut().main = Some(Err(e.to_string()));
                    return Ok(());
                }
            };
            engine.dispatch.clone().restore(js)?.call::<_, ()>(("main", "", p))
        });
        if let Err(exit) = main {
            return exit;
        }

        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Exit::Stopped;
            }
            if ready.is_some() {
                let main = shared.borrow_mut().main.take();
                match main {
                    Some(Ok(())) => {
                        if let Some(r) = ready.take() {
                            let _ = r.send(Ok(()));
                        }
                    }
                    Some(Err(e)) => return Exit::Fatal(e),
                    None => {}
                }
            }
            if let Err(exit) = engine.due_timers() {
                return exit;
            }
            let next = shared.borrow().timers.keys().next().map(|(at, _)| *at);
            let wait = match next {
                Some(at) => at.saturating_duration_since(Instant::now()),
                None => self.limits.idle,
            };
            let msg = match rx.recv_timeout(wait) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let s = shared.borrow();
                    let busy = ready.is_some()
                        || !s.timers.is_empty()
                        || !s.replies.is_empty()
                        || self.host.has_listeners()
                        || self.host.in_flight() > 0;
                    if busy {
                        continue;
                    }
                    return Exit::Idle;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Exit::Stopped,
            };
            let (kind, text) = match msg {
                Msg::Stop => return Exit::Stopped,
                Msg::Memory(reply) => {
                    let _ = reply.send(engine.rt.memory_usage().malloc_size.max(0) as u64);
                    continue;
                }
                Msg::Settle { id, result } => ("settle", settle_text(id, result)),
                Msg::Event { name, payload } => {
                    self.queued.fetch_sub(1, Ordering::AcqRel);
                    ("event", format!("{{\"name\":{},\"payload\":{payload}}}", json!(name)))
                }
                Msg::Invoke { mut call, reply } => {
                    let mut s = shared.borrow_mut();
                    s.counter += 1;
                    let req = s.counter;
                    // Callers that gave up waiting leave a closed channel behind.
                    s.replies.retain(|_, r| !r.is_closed());
                    s.replies.insert(req, reply);
                    call["req"] = json!(req);
                    ("invoke", call.to_string())
                }
            };
            if let Err(exit) = engine.dispatch(kind, text) {
                return exit;
            }
        }
    }

    fn install<'js>(&self, js: &Js<'js>, boot: &str, shared: &Rc<RefCell<Shared>>) -> rquickjs::Result<Dispatch> {
        let make: Function = js.eval(PRELUDE)?;

        let (host, tx, tokio, max, s) = (self.host.clone(), self.tx.clone(), self.tokio.clone(), self.limits.in_flight, shared.clone());
        let start = Function::new(js.clone(), move |id: u64, op: String, args: String| {
            let tx = tx.clone();
            if host.in_flight() >= max {
                let e = Error::conflict("Too many requests are waiting already").hint("Await earlier calls before making more.");
                let _ = tx.send(Msg::Settle { id, result: Err(e) });
                return;
            }
            let guard = host.enter();
            let host = host.clone();
            let job = tokio.spawn(async move {
                let result = host.request(&op, args).await;
                drop(guard);
                let _ = tx.send(Msg::Settle { id, result });
            });
            let mut s = s.borrow_mut();
            s.jobs.retain(|j| !j.is_finished());
            s.jobs.push(job.abort_handle());
        })?;

        let (host, s) = (self.host.clone(), shared.clone());
        let sync = Function::new(js.clone(), move |js: Js<'js>, op: String, args: String| -> rquickjs::Result<()> {
            sync_op(&host, &s, &op, &args).map_err(|e| rquickjs::Exception::throw_message(&js, &e.message))
        })?;

        let s = shared.clone();
        let done = Function::new(js.clone(), move |req: u64, ok: bool, text: String| {
            let mut s = s.borrow_mut();
            if req == 0 {
                s.main = Some(if ok { Ok(()) } else { Err(text) });
                return;
            }
            let Some(reply) = s.replies.remove(&req) else { return };
            let _ = reply.send(if ok { serde_json::from_str(&text).map_err(Error::from) } else { Err(Error::external(text)) });
        })?;

        let dispatch: Function = make.call((start, sync, done, boot))?;
        Ok(Persistent::save(js, dispatch))
    }
}

impl Engine<'_> {
    fn dispatch(&self, kind: &str, text: String) -> std::result::Result<(), Exit> {
        self.turn(|js| self.dispatch.clone().restore(js)?.call::<_, ()>((kind, text)))
    }

    fn due_timers(&self) -> std::result::Result<(), Exit> {
        // Only what is due now: a timer that sets itself to 0 ms must let messages through.
        let now = Instant::now();
        loop {
            let id = {
                let mut s = self.shared.borrow_mut();
                match s.timers.first_key_value() {
                    Some((&(at, _), _)) if at <= now => {}
                    _ => return Ok(()),
                }
                let Some((_, t)) = s.timers.pop_first() else { return Ok(()) };
                let id = t.id;
                if let Some(every) = t.every {
                    s.counter += 1;
                    let key = (Instant::now() + every, s.counter);
                    s.timers.insert(key, t);
                }
                id
            };
            self.dispatch("timer", id.to_string())?;
        }
    }

    /// Run `f` and every promise reaction it causes, under one time limit.
    fn turn(&self, f: impl for<'js> FnOnce(&Js<'js>) -> rquickjs::Result<()>) -> std::result::Result<(), Exit> {
        let (w, deadline) = (self.worker, &self.deadline);
        let stopped = || w.stop.load(Ordering::Relaxed);
        deadline.arm(w.limits.turn);
        let mut error = self.js.with(|js| f(&js).catch(&js).err().map(|e| e.to_string()));
        // Draining stops at the first job that throws. Endless chains of jobs are caught by the
        // interrupt handler, because every link of such a chain calls a function.
        while self.rt.is_job_pending() && !deadline.passed() && !stopped() {
            self.js.with(|js| {
                if let Err(e) = js.drain_jobs() {
                    let text = e.into_value(&js).map_or_else(|e| e.to_string(), |v| describe(&v));
                    error.get_or_insert(text);
                }
            });
        }
        deadline.disarm();
        if stopped() {
            return Err(Exit::Stopped);
        }
        if deadline.broken.load(Ordering::Relaxed) {
            return Err(Exit::Fatal(format!("its script ran for more than {} s without a pause", w.limits.turn.as_secs_f32())));
        }
        let escaped = error.is_some();
        let error = error.or_else(|| self.shared.borrow_mut().rejection.take().map(|r| format!("Unhandled rejection: {r}")));
        match error {
            Some(e) if e.contains("out of memory") => {
                Err(Exit::Fatal(format!("it used more than {} MB of memory", w.limits.memory / 1024 / 1024)))
            }
            Some(e) => {
                if escaped {
                    // `prelude.js` catches what plugins throw. When something gets past it, the
                    // answers it owes will never come, so nobody should wait for them.
                    for (_, reply) in self.shared.borrow_mut().replies.drain() {
                        let _ = reply.send(Err(Error::external(e.clone())));
                    }
                }
                w.host.log(LogLevel::Error, e);
                Ok(())
            }
            None => Ok(()),
        }
    }
}

fn settle_text(id: u64, result: Result<String>) -> String {
    match result {
        Ok(v) => format!("{{\"id\":{id},\"ok\":true,\"value\":{v}}}"),
        Err(e) => json!({ "id": id, "ok": false, "value": e }).to_string(),
    }
}

fn describe(v: &rquickjs::Value<'_>) -> String {
    if v.is_null() {
        // With no memory left there is none for an error either, so the engine throws this.
        return "null, which also means that the memory ran out".into();
    }
    match v.as_exception() {
        Some(e) => format!("{}\n{}", e.message().unwrap_or_default(), e.stack().unwrap_or_default()),
        None => v.as_string().and_then(|s| s.to_string().ok()).unwrap_or_else(|| "a value that is not an error".into()),
    }
}

/// Requests that finish at once and touch nothing outside the plugin.
fn sync_op(host: &Host, shared: &RefCell<Shared>, op: &str, args: &str) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(tag = "op")]
    enum Op {
        #[serde(rename = "log")]
        Log { level: LogLevel, text: String },
        #[serde(rename = "timer")]
        Timer { id: u64, ms: f64, repeat: bool },
        #[serde(rename = "clearTimer")]
        ClearTimer { id: u64 },
        #[serde(rename = "subscribe")]
        Subscribe { event: String },
        #[serde(rename = "refresh")]
        Refresh { panel: String },
    }
    let mut v: Value = serde_json::from_str(args)?;
    v["op"] = json!(op);
    match serde_json::from_value::<Op>(v)? {
        Op::Log { level, text } => host.log(level, text),
        Op::Timer { id, ms, repeat } => {
            let mut s = shared.borrow_mut();
            if s.timers.len() >= MAX_TIMERS {
                return Err(Error::conflict(format!("A plugin can have {MAX_TIMERS} timers at most")));
            }
            // A day is the longest wait; anything beyond needs a stored date anyway.
            let wait = Duration::from_millis(ms.clamp(0.0, 86_400_000.0) as u64);
            let every = repeat.then(|| wait.max(MIN_INTERVAL));
            s.counter += 1;
            let key = (Instant::now() + every.unwrap_or(wait), s.counter);
            s.timers.insert(key, Timer { id, every });
        }
        Op::ClearTimer { id } => shared.borrow_mut().timers.retain(|_, t| t.id != id),
        Op::Subscribe { event } => host.subscribe(&event)?,
        Op::Refresh { panel } => host.refresh(&panel),
    }
    Ok(())
}
