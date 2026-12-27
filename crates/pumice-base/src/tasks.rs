//! Long-running work with progress, cancellation and a result.

use crate::app::Ctx;
use crate::error::{Error, Result};
use crate::events::{Event, EventBus};
use crate::now_ms;
use crate::text::Text;
use parking_lot::Mutex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

const THROTTLE: Duration = Duration::from_millis(100);
/// Finished tasks kept for the activity list.
const HISTORY: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    None,
    Bytes,
    Items,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskInfo {
    pub id: String,
    /// Dotted kind, for example `instance.install`.
    pub kind: String,
    pub title: Text,
    /// What is happening right now.
    pub stage: Option<Text>,
    /// The thing the task works on, usually an instance id.
    pub subject: Option<String>,
    pub state: TaskState,
    /// 0 to 1, or null when unknown.
    pub progress: Option<f64>,
    pub done: u64,
    pub total: u64,
    pub unit: Unit,
    pub bytes_per_sec: u64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub error: Option<Error>,
    pub result: Option<Value>,
}

/// What to show for a new task.
pub struct TaskSpec {
    pub kind: &'static str,
    pub title: Text,
    pub subject: Option<String>,
}

impl TaskSpec {
    pub fn new(kind: &'static str, title: Text) -> Self {
        Self { kind, title, subject: None }
    }
    pub fn subject(mut self, id: impl Into<String>) -> Self {
        self.subject = Some(id.into());
        self
    }
}

struct Live {
    info: Mutex<LiveState>,
    cancel: CancellationToken,
    done: watch::Sender<bool>,
}

struct LiveState {
    info: TaskInfo,
    last_emit: Option<Instant>,
    speed_mark: (Instant, u64),
    bytes: u64,
}

#[derive(Clone)]
pub struct TaskManager {
    events: EventBus,
    tasks: Arc<Mutex<HashMap<String, Arc<Live>>>>,
    counter: Arc<AtomicU64>,
}

impl TaskManager {
    pub fn new(events: EventBus) -> Self {
        Self { events, tasks: Default::default(), counter: Default::default() }
    }

    /// Start `work` in the background and return immediately.
    pub fn spawn<F, Fut, R>(&self, ctx: &Ctx, spec: TaskSpec, work: F) -> TaskInfo
    where
        F: FnOnce(Ctx, TaskCtx) -> Fut + Send + 'static,
        Fut: Future<Output = Result<R>> + Send + 'static,
        R: Serialize + Send + 'static,
    {
        let id = format!("t{}", self.counter.fetch_add(1, Ordering::Relaxed) + 1);
        let info = TaskInfo {
            id: id.clone(),
            kind: spec.kind.into(),
            title: spec.title,
            stage: None,
            subject: spec.subject,
            state: TaskState::Running,
            progress: None,
            done: 0,
            total: 0,
            unit: Unit::None,
            bytes_per_sec: 0,
            started_at: now_ms(),
            finished_at: None,
            error: None,
            result: None,
        };
        let live = Arc::new(Live {
            info: Mutex::new(LiveState {
                info: info.clone(),
                last_emit: None,
                speed_mark: (Instant::now(), 0),
                bytes: 0,
            }),
            cancel: CancellationToken::new(),
            done: watch::channel(false).0,
        });
        self.prune();
        self.tasks.lock().insert(id, live.clone());
        let tctx = TaskCtx {
            live: Some(live.clone()),
            events: self.events.clone(),
            cancel: live.cancel.clone(),
            range: (0.0, 1.0),
            local: Arc::new(Mutex::new((0, 0))),
        };
        self.events.emit(Event::Task { task: info.clone() });

        let ctx = ctx.clone();
        let events = self.events.clone();
        tokio::spawn(async move {
            let cancel = live.cancel.clone();
            // The inner spawn turns a panic into a failed task instead of a stuck one.
            let mut job = tokio::spawn(work(ctx, tctx));
            let outcome = tokio::select! {
                r = &mut job => match r { Ok(r) => r, Err(e) => Err(e.into()) },
                _ = async { cancel.cancelled().await; tokio::time::sleep(Duration::from_secs(5)).await } => {
                    // Cooperative cancellation had its chance.
                    job.abort();
                    Err(Error::cancelled())
                }
            };
            let info = {
                let mut s = live.info.lock();
                s.info.finished_at = Some(now_ms());
                s.info.bytes_per_sec = 0;
                match outcome.and_then(|r| serde_json::to_value(r).map_err(Error::from)) {
                    Ok(v) => {
                        s.info.state = TaskState::Done;
                        s.info.progress = Some(1.0);
                        s.info.result = Some(v);
                    }
                    Err(e) if e.is_cancelled() || cancel.is_cancelled() => s.info.state = TaskState::Cancelled,
                    Err(e) => {
                        tracing::warn!(task = %s.info.kind, error = %e, "task failed");
                        s.info.state = TaskState::Failed;
                        s.info.error = Some(e);
                    }
                }
                s.info.clone()
            };
            live.done.send_replace(true);
            events.emit(Event::Task { task: info });
        });
        info
    }

    pub fn list(&self) -> Vec<TaskInfo> {
        let mut v: Vec<_> = self.tasks.lock().values().map(|t| t.info.lock().info.clone()).collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.started_at));
        v
    }

    pub fn get(&self, id: &str) -> Result<TaskInfo> {
        Ok(self.live(id)?.info.lock().info.clone())
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        self.live(id)?.cancel.cancel();
        Ok(())
    }

    /// Wait for a task and return its final state.
    pub async fn wait(&self, id: &str) -> Result<TaskInfo> {
        let live = self.live(id)?;
        let mut rx = live.done.subscribe();
        let _ = rx.wait_for(|d| *d).await;
        let info = live.info.lock().info.clone();
        Ok(info)
    }

    /// Wait for a task and unwrap its result.
    pub async fn wait_ok(&self, id: &str) -> Result<Value> {
        let t = self.wait(id).await?;
        match t.state {
            TaskState::Done => Ok(t.result.unwrap_or(Value::Null)),
            TaskState::Cancelled => Err(Error::cancelled()),
            _ => Err(t.error.unwrap_or_else(|| Error::internal("The task failed"))),
        }
    }

    /// True while a task with this kind prefix works on `subject`.
    pub fn busy(&self, kind_prefix: &str, subject: &str) -> bool {
        self.tasks.lock().values().any(|t| {
            let s = t.info.lock();
            s.info.state == TaskState::Running
                && s.info.kind.starts_with(kind_prefix)
                && s.info.subject.as_deref() == Some(subject)
        })
    }

    pub fn clear_finished(&self) {
        self.tasks.lock().retain(|_, t| t.info.lock().info.state == TaskState::Running);
    }

    fn live(&self, id: &str) -> Result<Arc<Live>> {
        self.tasks.lock().get(id).cloned().ok_or_else(|| Error::not_found(format!("No task {id}")))
    }

    fn prune(&self) {
        let mut tasks = self.tasks.lock();
        let mut finished: Vec<_> = tasks
            .iter()
            .filter_map(|(id, t)| t.info.lock().info.finished_at.map(|f| (f, id.clone())))
            .collect();
        if finished.len() > HISTORY {
            finished.sort();
            for (_, id) in finished.iter().take(finished.len() - HISTORY) {
                tasks.remove(id);
            }
        }
    }
}

/// Handle given to running work. Cheap to clone. `phase` carves out a slice of the bar.
#[derive(Clone)]
pub struct TaskCtx {
    live: Option<Arc<Live>>,
    events: EventBus,
    cancel: CancellationToken,
    range: (f64, f64),
    /// (done, total) of this phase.
    local: Arc<Mutex<(u64, u64)>>,
}

impl TaskCtx {
    /// A context that reports nowhere, for tests and quiet internal calls.
    pub fn silent() -> Self {
        Self {
            live: None,
            events: EventBus::default(),
            cancel: CancellationToken::new(),
            range: (0.0, 1.0),
            local: Default::default(),
        }
    }

    /// A sub-range of this context's progress, for example `phase(0.0, 0.3)`.
    pub fn phase(&self, from: f64, to: f64) -> Self {
        let (a, b) = self.range;
        let span = b - a;
        Self { range: (a + span * from, a + span * to), local: Default::default(), ..self.clone() }
    }

    pub fn stage(&self, text: Text) {
        self.update(true, |s| s.info.stage = Some(text));
    }

    /// Declare how much work this phase has.
    pub fn total(&self, total: u64, unit: Unit) {
        *self.local.lock() = (0, total);
        let start = self.range.0;
        self.update(true, |s| {
            s.info.done = 0;
            s.info.total = total;
            s.info.unit = unit;
            s.info.progress = Some(s.info.progress.unwrap_or(0.0).max(start));
        });
    }

    pub fn advance(&self, n: u64) {
        let (done, total) = {
            let mut l = self.local.lock();
            l.0 += n;
            *l
        };
        let (a, b) = self.range;
        self.update(false, |s| {
            s.info.done = done;
            s.info.total = total.max(done);
            if total > 0 {
                let p = a + (b - a) * (done as f64 / total as f64).min(1.0);
                // Progress never moves backwards, even when phases overlap.
                s.info.progress = Some(s.info.progress.unwrap_or(0.0).max(p));
            }
            if s.info.unit == Unit::Bytes {
                s.bytes += n;
                let (at, mark) = s.speed_mark;
                let dt = at.elapsed().as_secs_f64();
                if dt >= 0.5 {
                    let now = (s.bytes - mark) as f64 / dt;
                    let old = s.info.bytes_per_sec as f64;
                    s.info.bytes_per_sec = if old > 0.0 { old * 0.6 + now * 0.4 } else { now } as u64;
                    s.speed_mark = (Instant::now(), s.bytes);
                }
            }
        });
    }

    /// Give back progress, for a download that has to restart.
    pub fn retreat(&self, n: u64) {
        let mut l = self.local.lock();
        l.0 = l.0.saturating_sub(n);
    }

    pub fn finish_phase(&self) {
        let end = self.range.1;
        self.update(true, |s| s.info.progress = Some(s.info.progress.unwrap_or(0.0).max(end)));
    }

    /// Return early with a cancelled error when the user asked to stop.
    pub fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() { Err(Error::cancelled()) } else { Ok(()) }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub async fn cancelled(&self) {
        self.cancel.cancelled().await
    }

    pub fn token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    pub fn id(&self) -> Option<String> {
        self.live.as_ref().map(|l| l.info.lock().info.id.clone())
    }

    fn update(&self, force: bool, f: impl FnOnce(&mut LiveState)) {
        let Some(live) = &self.live else { return };
        let snapshot = {
            let mut s = live.info.lock();
            f(&mut s);
            if s.info.state != TaskState::Running {
                return;
            }
            let due = force || s.last_emit.is_none_or(|t| t.elapsed() >= THROTTLE);
            if !due {
                return;
            }
            s.last_emit = Some(Instant::now());
            s.info.clone()
        };
        self.events.emit(Event::Task { task: snapshot });
    }
}
