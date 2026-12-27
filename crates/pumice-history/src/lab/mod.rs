//! `lab.*`: measure instead of guess. An experiment runs variants of an instance in turns, on the
//! same world, and says how sure the result is.
//!
//! Experiments are saved in `<data>/lab/<id>.json`, after every run.

pub mod patch;
pub mod runner;
pub mod stats;
pub mod suggest;

use crate::timeline;
use patch::Patch;
use pumice_base::prelude::*;
use runner::{Installed, Launcher, Sample};
use stats::{Certainty, Compared, Metric, Spread};
use std::collections::BTreeMap;

pub fn launcher(ctx: &Ctx) -> Arc<dyn Launcher> {
    ctx.ext::<Installed>().0.clone()
}

/// One side of the comparison. The first variant is what the others are compared with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Variant {
    /// Filled in by `lab.create` when empty.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Nothing means the instance as it is.
    #[serde(default)]
    pub patches: Vec<Patch>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct LabCreateParams {
    pub instance: String,
    pub name: String,
    /// Folder of the world to play in. Without one, only the start-up is measured.
    pub world: Option<String>,
    /// Two to six.
    pub variants: Vec<Variant>,
    /// Runs per variant that count, 2 to 20. Five give a solid answer; less than four never give a
    /// certain one.
    pub repetitions: u32,
    /// Measured time per run in seconds, 20 to 600.
    pub duration_secs: u32,
    /// Time after entering the world that does not count: chunks load and code compiles.
    pub warmup_secs: u32,
}

impl Default for LabCreateParams {
    fn default() -> Self {
        Self {
            instance: String::new(),
            name: String::new(),
            world: None,
            variants: vec![],
            repetitions: 5,
            duration_secs: 60,
            warmup_secs: 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Done,
    /// Crashed or closed too early; it does not count.
    Failed,
}

/// One start of the game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LabRun {
    pub variant: String,
    pub round: u32,
    pub session: String,
    pub at: i64,
    pub state: RunState,
    pub problem: Option<Text>,
    pub metrics: Sample,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub id: String,
    pub instance: String,
    pub name: String,
    pub world: Option<String>,
    pub variants: Vec<Variant>,
    pub repetitions: u32,
    pub duration_secs: u32,
    pub warmup_secs: u32,
    pub created_at: i64,
    /// When all runs were done.
    pub finished_at: Option<i64>,
    pub runs: Vec<LabRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentInfo {
    #[serde(flatten)]
    pub experiment: Experiment,
    /// Runs that count, done and planned.
    pub runs_done: u32,
    pub runs_total: u32,
    /// Time left, roughly.
    pub estimate_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariantResult {
    pub id: String,
    pub name: String,
    pub runs: u32,
    pub failed: u32,
    /// Values per metric. Metrics the game did not give are absent.
    pub metrics: BTreeMap<Metric, Spread>,
    /// Against the first variant. Empty for the first one.
    pub compared: Vec<Compared>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MetricInfo {
    pub metric: Metric,
    pub title: Text,
    /// `fps`, `ms`, `mb` or `percent`.
    pub unit: String,
    #[serde(rename = "higherIsBetter")]
    pub higher_is_better: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LabResult {
    pub experiment: Experiment,
    pub variants: Vec<VariantResult>,
    /// Metrics that were measured, most important first.
    pub metrics: Vec<MetricInfo>,
    /// The answer in one or two sentences.
    pub summary: Vec<Text>,
    /// Variant worth keeping. Null when no difference is certain enough.
    pub winner: Option<String>,
    /// What limits the result.
    pub notes: Vec<Text>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabListParams {
    /// All when absent.
    #[serde(default)]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabParams {
    /// Id of the experiment.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabRunParams {
    pub id: String,
    /// Forget earlier runs. Without it, a stopped experiment goes on where it was.
    #[serde(default)]
    pub restart: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabApplyParams {
    pub id: String,
    /// Id of the variant to adopt.
    pub variant: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabSuggestParams {
    pub instance: String,
}

fn file(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(Error::invalid("This is not the id of an experiment"));
    }
    Ok(ctx.paths.root().join("lab").join(format!("{id}.json")))
}

pub fn load(ctx: &Ctx, id: &str) -> Result<Experiment> {
    fsx::read_json_opt(&file(ctx, id)?)?.ok_or_else(|| Error::not_found("This experiment does not exist any more"))
}

pub fn save(ctx: &Ctx, e: &Experiment) -> Result<()> {
    fsx::write_json(&file(ctx, &e.id)?, e)?;
    ctx.events.emit(Event::Custom { topic: "lab".into(), payload: json!({ "id": e.id, "instance": e.instance }) });
    Ok(())
}

pub fn all(ctx: &Ctx) -> Result<Vec<Experiment>> {
    let mut out: Vec<Experiment> = vec![];
    for f in std::fs::read_dir(ctx.paths.root().join("lab")).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|x| x == "json") {
            match fsx::read_json(&f.path()) {
                Ok(e) => out.push(e),
                Err(e) => tracing::warn!("skipping an experiment: {e}"),
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.created_at));
    Ok(out)
}

/// Seconds for a whole experiment.
pub fn estimate(ctx: &Ctx, p: &LabCreateParams) -> u64 {
    let known = pumice_insight::stats::db::select(
        ctx,
        "WHERE instance = ?1 AND ready_at IS NOT NULL ORDER BY started_at DESC LIMIT 5",
        &[&p.instance],
    )
    .unwrap_or_default();
    let start =
        pumice_insight::perf::math::median(&known.iter().filter_map(|r| r.startup_ms).map(|v| v as f64 / 1000.0).collect::<Vec<_>>())
            .unwrap_or(45.0) as u64;
    let play = if p.world.is_some() { (p.warmup_secs + p.duration_secs) as u64 } else { 3 };
    let n = p.variants.len() as u64;
    // Closing the game and copying the world take their time too.
    n * p.repetitions as u64 * (start + play + 12) + n * (start + 20)
}

fn info(ctx: &Ctx, e: Experiment) -> ExperimentInfo {
    let runs_done = e.runs.iter().filter(|r| r.state == RunState::Done).count() as u32;
    let runs_total = e.variants.len() as u32 * e.repetitions;
    let p = LabCreateParams {
        instance: e.instance.clone(),
        world: e.world.clone(),
        variants: e.variants.clone(),
        repetitions: e.repetitions,
        duration_secs: e.duration_secs,
        warmup_secs: e.warmup_secs,
        ..Default::default()
    };
    let left = if e.finished_at.is_some() {
        0
    } else {
        estimate(ctx, &p) * (runs_total.saturating_sub(runs_done)) as u64 / runs_total.max(1) as u64
    };
    ExperimentInfo { experiment: e, runs_done, runs_total, estimate_secs: left }
}

pub fn create(ctx: &Ctx, p: LabCreateParams) -> Result<Experiment> {
    let inst = ctx.instances.find(&p.instance)?;
    if inst.game != pumice_base::instance::GameKind::Java {
        return Err(Error::unsupported("Only Minecraft: Java Edition can be measured"));
    }
    if !(2..=6).contains(&p.variants.len()) {
        return Err(Error::invalid("An experiment needs two to six variants"));
    }
    if !(2..=20).contains(&p.repetitions) || p.world.is_some() && (!(20..=600).contains(&p.duration_secs) || p.warmup_secs > 600) {
        return Err(Error::invalid("Use 2 to 20 repetitions, 20 to 600 seconds per run and up to 600 seconds of warm-up"));
    }
    if let Some(w) = &p.world
        && (w.contains(['/', '\\']) || !fsx::safe_join(&ctx.paths.game_dir(&inst.id), &format!("saves/{w}"))?.is_dir())
    {
        return Err(Error::not_found(format!("There is no world called \"{w}\"")));
    }
    let repo = timeline::repo::Repo::new(ctx, &inst.id);
    let mut variants = p.variants;
    for (n, v) in variants.iter_mut().enumerate() {
        v.name = v.name.trim().to_string();
        if v.name.is_empty() {
            return Err(Error::invalid("Every variant needs a name"));
        }
        v.id = format!("v{}", n + 1);
        for x in &v.patches {
            if let Patch::Snapshot { id } = x {
                repo.get(id)?;
            }
        }
    }
    let twin = |i: usize| variants[..i].iter().any(|v| v.patches == variants[i].patches);
    if let Some(i) = (1..variants.len()).find(|i| twin(*i)) {
        return Err(Error::invalid(format!("\"{}\" is the same as another variant", variants[i].name)));
    }
    let now = now_ms();
    let id = (now..).map(|n| format!("lab-{n:x}")).find(|i| file(ctx, i).is_ok_and(|f| !f.exists())).ctx("No free id")?;
    let name = if p.name.trim().is_empty() {
        variants.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(" / ")
    } else {
        p.name.trim().to_string()
    };
    let e = Experiment {
        id,
        instance: inst.id.clone(),
        name,
        world: p.world,
        variants,
        repetitions: p.repetitions,
        duration_secs: p.duration_secs,
        warmup_secs: p.warmup_secs,
        created_at: now,
        finished_at: None,
        runs: vec![],
    };
    save(ctx, &e)?;
    Ok(e)
}

/// Differences in percent that nobody should pay for with more memory, unless they are certain.
const CLOSE: f64 = 5.0;

pub fn result(e: Experiment) -> LabResult {
    let of = |v: &Variant, m: Metric| -> Vec<f64> {
        e.runs.iter().filter(|r| r.variant == v.id && r.state == RunState::Done).filter_map(|r| r.metrics.get(&m).copied()).collect()
    };
    let base = &e.variants[0];
    let variants: Vec<VariantResult> = e
        .variants
        .iter()
        .map(|v| {
            let count = |s| e.runs.iter().filter(|r| r.variant == v.id && r.state == s).count() as u32;
            VariantResult {
                id: v.id.clone(),
                name: v.name.clone(),
                runs: count(RunState::Done),
                failed: count(RunState::Failed),
                metrics: Metric::ALL.iter().filter_map(|m| Some((*m, stats::spread(&of(v, *m))?))).collect(),
                compared: if v.id == base.id {
                    vec![]
                } else {
                    Metric::ALL.iter().filter_map(|m| stats::compare(*m, &of(base, *m), &of(v, *m), &base.name, &v.name)).collect()
                },
            }
        })
        .collect();
    let metrics: Vec<MetricInfo> = Metric::ALL
        .iter()
        .filter(|m| variants.iter().any(|v| v.metrics.contains_key(m)))
        .map(|m| MetricInfo { metric: *m, title: m.title(), unit: m.unit().into(), higher_is_better: m.higher_is_better() })
        .collect();
    // What people came for: frames when they were measured, the start otherwise.
    let main = [Metric::Fps, Metric::Tick, Metric::Startup].into_iter().find(|m| metrics.iter().any(|x| x.metric == *m));
    let mut summary: Vec<Text> =
        variants.iter().flat_map(|v| v.compared.iter().filter(|c| Some(c.metric) == main).map(|c| c.verdict.clone())).collect();
    // A steadier picture can matter more than the average.
    if main == Some(Metric::Fps) {
        summary.extend(variants.iter().flat_map(|v| {
            v.compared.iter().filter(|c| c.metric == Metric::GcPause && c.certainty == Certainty::VeryLikely).map(|c| c.verdict.clone())
        }));
    }
    let gain = |v: &VariantResult| {
        let c = v.compared.iter().find(|c| Some(c.metric) == main)?;
        let better = c.better?;
        // Never recommend more frames on average that are paid for with stutter.
        let stutter = v.compared.iter().any(|c| c.metric == Metric::FpsLow && c.better == Some(false));
        Some(if better && !stutter { c.change_pct.abs() } else { -c.change_pct.abs() })
    };
    let rivals: Vec<(&VariantResult, Option<f64>)> = variants[1..].iter().map(|v| (v, gain(v))).collect();
    let good: Vec<(&VariantResult, f64)> = rivals.iter().filter_map(|(v, g)| Some((*v, (*g)?))).filter(|(_, g)| *g > 0.0).collect();
    let best = good.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(best, _)| {
        // The first of several that are as good as each other: it changes the least, such as 4 GB instead of 6 GB.
        let tie = good.iter().take_while(|(v, _)| v.id != best.id).find_map(|(v, _)| {
            let find = |id: &str| e.variants.iter().find(|x| x.id == id);
            let m = main?;
            let c = stats::compare(m, &of(find(&v.id)?, m), &of(find(&best.id)?, m), &v.name, &best.name)?;
            (c.better != Some(true) && c.change_pct.abs() < CLOSE).then(|| (v.id.clone(), c.verdict))
        });
        tie.map_or((best.id.clone(), None), |(id, verdict)| (id, Some(verdict)))
    });
    summary.extend(best.iter().filter_map(|(_, verdict)| verdict.clone()));
    let winner = best
        .map(|(id, _)| id)
        .or_else(|| (!rivals.is_empty() && rivals.iter().all(|(_, g)| g.is_some_and(|g| g < 0.0))).then(|| base.id.clone()));

    let mut notes = vec![];
    let has = |m| metrics.iter().any(|x| x.metric == m);
    if e.world.is_some() && !e.runs.is_empty() && !has(Metric::Fps) {
        notes.push(text!(
            "lab.note.noFps",
            "This version of Minecraft does not report its frame rate (1.21.11 and later do), so only the other numbers were compared."
        ));
    }
    if e.finished_at.is_none() && !e.runs.is_empty() {
        notes.push(text!("lab.note.unfinished", "Not all runs are done, so this can still change."));
    }
    if e.repetitions < 4 {
        notes.push(text!("lab.note.few", "With fewer than four runs per variant, no difference can be called certain."));
    }
    for v in variants.iter().filter(|v| v.failed > 0) {
        notes.push(text!("lab.note.failed", "{name} failed {count} times. Those runs do not count.", name = v.name, count = v.failed));
    }
    if e.world.is_some() && has(Metric::Fps) {
        notes.push(text!(
            "lab.note.scene",
            "Measured standing still where the world was saved, without a frame limit. Other places can behave differently."
        ));
    }
    LabResult { variants, metrics, summary, winner, notes, experiment: e }
}

/// Only one experiment at a time: two would disturb each other.
#[derive(Default)]
struct Busy(Arc<tokio::sync::Mutex<()>>);

pub fn register(r: &mut Registry) {
    use Scope::{GameLaunch, GameLogs, InstancesWrite};
    r.add("lab.experiments", GameLogs, "Experiments, newest first.", |ctx, p: LabListParams| async move {
        let id = p.instance.map(|i| ctx.instances.find(&i).map(|i| i.id.clone())).transpose()?;
        fsx::blocking(move || {
            Ok(all(&ctx)?.into_iter().filter(|e| id.as_ref().is_none_or(|i| *i == e.instance)).map(|e| info(&ctx, e)).collect::<Vec<_>>())
        })
        .await
    });
    r.add(
        "lab.create",
        InstancesWrite,
        "Plan an experiment: variants of an instance to compare on the same world, or only by start-up time.",
        |ctx, p: LabCreateParams| async move { fsx::blocking(move || Ok(info(&ctx, create(&ctx, p)?))).await },
    );
    r.add(
        "lab.run",
        GameLaunch,
        "Run an experiment. The game starts and stops many times; cancelling is safe. The result is a LabResult.",
        |ctx, p: LabRunParams| async move {
            let (c, id) = (ctx.clone(), p.id.clone());
            let mut e = fsx::blocking(move || load(&c, &id)).await?;
            let turn = ctx.ext::<Busy>().0.clone().try_lock_owned();
            let turn = turn.map_err(|_| Error::conflict("Another experiment is running").hint("Wait for it, or cancel it."))?;
            if p.restart || e.finished_at.is_some() {
                e.runs.clear();
                e.finished_at = None;
            }
            let spec = TaskSpec::new("lab.run", text!("task.lab.run", "Experiment: {name}", name = e.name)).subject(&e.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let _turn = turn;
                let mut e = runner::run(&ctx, e, &t).await?;
                e.finished_at = Some(now_ms());
                fsx::blocking(move || {
                    save(&ctx, &e)?;
                    Ok(result(e))
                })
                .await
            }))
        },
    );
    r.add(
        "lab.result",
        GameLogs,
        "Numbers of an experiment with their uncertainty, and a verdict in plain words.",
        |ctx, p: LabParams| async move { fsx::blocking(move || Ok(result(load(&ctx, &p.id)?))).await },
    );
    r.add("lab.delete", InstancesWrite, "Delete an experiment and its numbers.", |ctx, p: LabParams| async move {
        if ctx.tasks.busy("lab.run", &p.id) {
            return Err(Error::conflict("This experiment is running").hint("Cancel it first."));
        }
        fsx::blocking(move || fsx::remove_all(&file(&ctx, &p.id)?)).await?;
        Ok(Ok_::Yes)
    })
    .destructive();
    r.add(
        "lab.apply",
        InstancesWrite,
        "Adopt a variant in the real instance. The present is recorded first. The result is an Instance.",
        |ctx, p: LabApplyParams| async move {
            let (c, id) = (ctx.clone(), p.id.clone());
            let e = fsx::blocking(move || load(&c, &id)).await?;
            let v = e
                .variants
                .iter()
                .find(|v| v.id == p.variant)
                .ok_or_else(|| Error::not_found("The experiment has no such variant"))?
                .clone();
            let inst = ctx.instances.get(&e.instance)?;
            let spec = TaskSpec::new("lab.apply", text!("task.lab.apply", "Using {variant} in {name}", variant = v.name, name = inst.name))
                .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { apply(&ctx, &inst.id, &v, &t).await }))
        },
    );
    r.add("lab.suggest", GameLogs, "Experiments worth running for an instance, ready to create.", |ctx, p: LabSuggestParams| async move {
        let inst = ctx.instances.find(&p.instance)?;
        fsx::blocking(move || suggest::suggest(&ctx, &inst)).await
    });
}

pub async fn apply(ctx: &Ctx, instance: &str, v: &Variant, task: &TaskCtx) -> Result<Instance> {
    let (c, id) = (ctx.clone(), instance.to_string());
    fsx::blocking(move || timeline::ops::not_running(&c, &id)).await?;
    // Taken whatever the settings say: adopting a variant must always be reversible.
    let reason = text!("timeline.reason.lab", "Before using the variant {name}", name = v.name);
    timeline::snapshot(ctx, instance, timeline::ops::Take::auto(reason)).await?;
    if let Some(s) = v.patches.iter().find_map(|p| if let Patch::Snapshot { id } = p { Some(id.clone()) } else { None }) {
        let (c, id, t, name) = (ctx.clone(), instance.to_string(), task.clone(), v.name.clone());
        fsx::blocking(move || {
            let lock = timeline::ops::lock_of(&c, &id);
            let _l = lock.lock();
            timeline::ops::restore(&c, &id, &s, &[], text!("timeline.reason.labApply", "Used the variant {name}", name = name), &t)
        })
        .await?;
    }
    patch::apply(ctx, instance, &v.patches, task).await?;
    Ok((*ctx.instances.get(instance)?).clone())
}

#[cfg(test)]
mod tests;
