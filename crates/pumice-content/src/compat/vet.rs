//! The same check for files that are not in the instance yet: before installing and before updating.

use super::findings::Finding;
use super::{Around, Candidate, Certainty, CompatReport, fix};
use crate::install::{self, Item};
use crate::model::{Version, squash};
use crate::resolve::{InstallPlan, PlanProblem, PlanProblemKind, StepReason};
use pumice_base::content::ContentKind;
use pumice_base::prelude::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Only planning should not fetch more than this. Whatever is fetched is used when it is installed.
const MAX_AHEAD: u64 = 80 << 20;
/// Rounds of exchanging versions. Every round looks at all mods again.
const MAX_ROUNDS: usize = 8;
/// Every version that is tried has to be downloaded, and somebody is looking at the dialog.
const PATIENCE: Duration = Duration::from_secs(10);

/// Compare the mods of a plan with what is installed, and write down what is new. Versions that nobody
/// asked for by name are exchanged for older ones when that avoids a crash.
///
/// `picked` tells for each item whether somebody chose this very version. `ahead` is true while nothing
/// is decided yet.
pub(crate) async fn plan(
    ctx: &Ctx,
    inst: &Instance,
    out: &mut InstallPlan,
    items: &mut [Item],
    picked: &[bool],
    ahead: bool,
) -> Result<()> {
    let mods: Vec<usize> = (0..items.len()).filter(|i| items[*i].kind == Some(ContentKind::Mod)).collect();
    if mods.is_empty() || inst.loader.is_none() {
        return Ok(());
    }
    let fresh = |i: &Item| i.version.primary().filter(|f| !f.sha1.as_deref().is_some_and(|h| ctx.store.has(h))).map_or(0, |f| f.size);
    if ahead && mods.iter().map(|i| fresh(&items[*i])).sum::<u64>() > MAX_AHEAD {
        return Ok(());
    }
    let Some(mut s) = Stand::new(ctx, inst, items, &mods).await? else { return Ok(()) };
    let mut tried: HashSet<String> = HashSet::new();
    let began = Instant::now();
    for _ in 0..MAX_ROUNDS {
        // Something that would stop the game, and that another version may avoid.
        let bad = s.news().into_iter().filter(|f| f.certainty <= Certainty::Probably && !fix::hopeless(f)).find_map(|f| {
            let i = mods.iter().find(|i| !picked[**i] && s.is_in(&f, **i) && !tried.contains(&items[**i].version.project_id))?;
            Some((f, *i))
        });
        let Some((f, i)) = bad else { break };
        tried.insert(items[i].version.project_id.clone());
        let first = items[i].version.clone();
        for v in fix::alternatives(ctx, inst, &first).await.unwrap_or_default() {
            if began.elapsed() > PATIENCE {
                break;
            }
            let before = s.badness();
            let Some(back) = s.exchange(i, &items[i], v.clone()).await? else { continue };
            if s.badness() < before {
                tracing::info!(project = first.project_id, from = first.number, to = v.number, "an older version fits better");
                swap(out, i, &first, &v, &f);
                items[i].version = v;
                break;
            }
            s.undo(i, back).await?;
        }
    }
    let names = |f: &Finding| f.mods.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    out.findings = s.news().into_iter().filter(|f| !out.problems.iter().any(|p| told(p, &names(f)))).collect();
    Ok(())
}

/// Whether the plan already says that these two do not go together.
fn told(p: &PlanProblem, names: &[String]) -> bool {
    // One side has the title of the project, the other the name in the file: "Iris Shaders" and "Iris".
    let same = |title: &str, name: &str| squash(title).starts_with(&squash(name)) || squash(name).starts_with(&squash(title));
    let titles: Vec<&str> = ["a", "b"].iter().filter_map(|k| p.message.args.get(*k)?.as_str()).collect();
    p.kind == PlanProblemKind::Incompatible
        && names.len() == 2
        && titles.len() == 2
        && titles.iter().all(|t| names.iter().any(|n| same(t, n)))
}

fn swap(out: &mut InstallPlan, i: usize, from: &Version, to: &Version, f: &Finding) {
    let file = to.primary().cloned().unwrap_or_default();
    let s = &mut out.steps[i];
    out.download_size = out.download_size.saturating_sub(s.size) + file.size;
    s.version_id = to.id.clone();
    s.version = to.number.clone();
    s.channel = to.channel;
    s.file_name = file.name;
    s.size = file.size;
    s.instead_of = Some(from.number.clone());
    s.because = Some(f.message.clone());
}

/// Take out the updates with which the game would not start any more. What is installed stays.
pub(crate) async fn hold_back(ctx: &Ctx, inst: &Instance, out: &mut InstallPlan, items: &mut Vec<Item>) -> Result<()> {
    for _ in 0..MAX_ROUNDS {
        let mods: Vec<usize> = (0..items.len()).filter(|i| items[*i].kind == Some(ContentKind::Mod)).collect();
        if mods.is_empty() || inst.loader.is_none() {
            return Ok(());
        }
        let Some(s) = Stand::new(ctx, inst, items, &mods).await? else { return Ok(()) };
        let news = s.news();
        let mut held: Vec<usize> = vec![];
        for f in news.iter().filter(|f| f.certainty == Certainty::WillCrash) {
            // Of two updates that do not go together, one is enough to hold back.
            let mut list = mods.iter().filter(|i| s.is_in(f, **i) && items[**i].replaces.is_some());
            if let Some(i) = list.next_back().copied().filter(|i| !held.contains(i)) {
                held.push(i);
                out.held.push(crate::resolve::HeldUpdate {
                    title: items[i].title.clone().unwrap_or_else(|| items[i].version.name.clone()),
                    path: items[i].replaces.clone().unwrap_or_default(),
                    version: items[i].version.number.clone(),
                    because: f.message.clone(),
                });
            }
        }
        if held.is_empty() {
            out.findings = news;
            return Ok(());
        }
        let mut n = 0;
        items.retain(|_| {
            n += 1;
            !held.contains(&(n - 1))
        });
        let gone: HashSet<String> = out.held.iter().map(|h| h.path.clone()).collect();
        out.steps.retain(|s| s.reason == StepReason::Dependency || !s.replaces.as_ref().is_some_and(|p| gone.contains(p)));
    }
    Ok(())
}

/// The instance as it would be.
struct Stand<'a> {
    ctx: &'a Ctx,
    inst: Arc<Instance>,
    around: Around,
    before: CompatReport,
    after: CompatReport,
    list: Vec<Candidate>,
    /// Item number and its place in `list`.
    places: Vec<(usize, usize)>,
}

impl<'a> Stand<'a> {
    async fn new(ctx: &'a Ctx, inst: &Instance, items: &[Item], mods: &[usize]) -> Result<Option<Self>> {
        let inst = Arc::new(inst.clone());
        let around = Around::of(ctx, &inst).await?;
        let mut list = super::candidates(ctx, &inst).await?;
        let before = run(ctx, &inst, &list, &around).await?;
        let picked: Vec<Item> = mods.iter().map(|i| items[*i].clone()).collect();
        // Not being able to look ahead is no reason to stop an installation.
        let new = match install::preview(ctx, &inst, picked).await {
            Ok(n) => n,
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => {
                tracing::info!(instance = %inst.id, "installing without a look ahead: {e}");
                return Ok(None);
            }
        };
        let gone: HashSet<&str> = items.iter().filter_map(|i| i.replaces.as_deref()).collect();
        list.retain(|c| !gone.contains(c.entry.path.as_str()));
        let mut places = vec![];
        for (i, c) in mods.iter().zip(new) {
            places.push((*i, list.len()));
            list.push(c);
        }
        let after = run(ctx, &inst, &list, &around).await?;
        Ok(Some(Self { ctx, inst, around, before, after, list, places }))
    }

    fn path(&self, item: usize) -> Option<&str> {
        self.places.iter().find(|(i, _)| *i == item).map(|(_, p)| self.list[*p].entry.path.as_str())
    }

    fn is_in(&self, f: &Finding, item: usize) -> bool {
        self.path(item).is_some_and(|p| f.mods.iter().any(|m| m.path == p))
    }

    /// Findings that are not there now and that somebody should know about.
    fn news(&self) -> Vec<Finding> {
        let new: HashSet<&str> = self.places.iter().map(|(_, p)| self.list[*p].entry.path.as_str()).collect();
        let old: HashSet<&str> = self.before.findings.iter().map(|f| f.id.as_str()).collect();
        let about = |f: &&Finding| f.mods.iter().any(|m| new.contains(m.path.as_str())) || !old.contains(f.id.as_str());
        self.after
            .findings
            .iter()
            .filter(|f| f.certainty < Certainty::Information && !old.contains(f.id.as_str()))
            .filter(about)
            .cloned()
            .collect()
    }

    fn badness(&self) -> (usize, usize) {
        let count = |c: Certainty| self.news().iter().filter(|f| f.certainty == c).count();
        (count(Certainty::WillCrash), count(Certainty::Probably))
    }

    async fn exchange(&mut self, item: usize, old: &Item, v: Version) -> Result<Option<Candidate>> {
        let Some((_, at)) = self.places.iter().find(|(i, _)| *i == item).copied() else { return Ok(None) };
        let mut new = old.clone();
        new.version = v;
        let Some(c) = install::preview(self.ctx, &self.inst, vec![new]).await?.pop() else { return Ok(None) };
        let back = std::mem::replace(&mut self.list[at], c);
        self.after = run(self.ctx, &self.inst, &self.list, &self.around).await?;
        Ok(Some(back))
    }

    async fn undo(&mut self, item: usize, back: Candidate) -> Result<()> {
        if let Some((_, at)) = self.places.iter().find(|(i, _)| *i == item).copied() {
            self.list[at] = back;
            self.after = run(self.ctx, &self.inst, &self.list, &self.around).await?;
        }
        Ok(())
    }
}

async fn run(ctx: &Ctx, inst: &Arc<Instance>, list: &[Candidate], around: &Around) -> Result<CompatReport> {
    let (c, i, l, a) = (ctx.clone(), inst.clone(), list.to_vec(), around.clone());
    fsx::blocking(move || super::run(&c, &i, &l, &a)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_it_once() {
        let problem = |a: &str, b: &str| PlanProblem {
            kind: PlanProblemKind::Incompatible,
            message: text!("content.plan.incompatible", "{a} does not work together with {b}. {why}", a = a, b = b, why = ""),
            subject: a.into(),
            url: None,
            serious: true,
            manual: None,
            instead: None,
        };
        let names = ["Sodium".to_string(), "Iris".to_string()];
        assert!(told(&problem("Iris Shaders", "Sodium"), &names));
        assert!(!told(&problem("Iris Shaders", "Canvas"), &names));
    }
}
