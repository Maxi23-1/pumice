//! Ready-made experiments that answer common questions.

use super::patch::Patch;
use super::{LabCreateParams, Variant, estimate};
use crate::files::FileKind;
use crate::timeline::diff::ChangeOp;
use crate::timeline::{self, repo::Repo};
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_game::tuning::hardware::Hardware;
use pumice_game::tuning::presets::Preset;
use pumice_game::tuning::recommend::safe_max;
use pumice_insight::perf::startup;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub title: Text,
    pub why: Text,
    /// Pass it to `lab.create`, changed or not.
    pub experiment: LabCreateParams,
    /// How long the whole experiment takes, roughly.
    pub estimate_secs: u64,
}

fn variant(name: impl Into<String>, patches: Vec<Patch>) -> Variant {
    Variant { id: String::new(), name: name.into(), patches }
}

pub fn suggest(ctx: &Ctx, inst: &Instance) -> Result<Vec<Suggestion>> {
    let mut out = vec![];
    let world =
        pumice_insight::stats::db::last_world(ctx, &inst.id).filter(|w| ctx.paths.game_dir(&inst.id).join("saves").join(w).is_dir());
    let mut add = |id: &str, title: Text, why: Text, name: String, variants: Vec<Variant>, world: Option<String>| {
        let experiment = LabCreateParams { instance: inst.id.clone(), name, world, variants, ..Default::default() };
        out.push(Suggestion { id: id.into(), title, why, estimate_secs: estimate(ctx, &experiment), experiment });
    };
    let preset = |p: Preset| variant(p.title().en, vec![Patch::Jvm { preset: Some(p.id()), args: None }]);

    if world.is_some() {
        // Below Java 21 both presets use the same collector, so there is nothing to compare.
        if modern(&inst.mc_version) {
            add(
                "gc",
                text!("lab.suggest.gc", "Which memory cleaner is better here?"),
                text!(
                    "lab.suggest.gc.why",
                    "One pauses the game now and then, the other cleans while you play but costs some processor time. Which wins depends on your computer."
                ),
                "Memory cleaner".into(),
                vec![preset(Preset::Balanced), preset(Preset::LowLatency)],
                world.clone(),
            );
        }
        let most = safe_max(Hardware::read(false).total_mb, false);
        let sizes: Vec<u32> = [2048, 4096, 6144, 8192].into_iter().filter(|m| *m <= most).collect();
        if sizes.len() > 1 {
            let take = &sizes[sizes.len().saturating_sub(3)..];
            add(
                "memory",
                text!("lab.suggest.memory", "How much memory does it need?"),
                text!("lab.suggest.memory.why", "Too little makes the game stutter, and too much does not help."),
                "Memory".into(),
                take.iter()
                    .map(|m| {
                        variant(format!("{} GB", m / 1024), vec![Patch::Memory { memory: MemoryChoice::Fixed { min_mb: 512, max_mb: *m } }])
                    })
                    .collect(),
                world.clone(),
            );
        }
    }
    let on_off = |name: &str, path: &str| {
        vec![
            variant(format!("With {name}"), vec![]),
            variant(format!("Without {name}"), vec![Patch::Mods { enable: vec![], disable: vec![path.to_string()] }]),
        ]
    };
    let lock = pumice_base::content::ContentLock::load(ctx, &inst.id)?;
    if let Ok(r) = startup::load(ctx, &inst.id, None)
        && let Some(slow) = r.mods.iter().max_by_key(|m| m.ms).filter(|m| m.ms >= 2000)
        && let Some(e) = lock.entries.iter().find(|e| e.enabled && e.mod_ids.contains(&slow.mod_id))
    {
        add(
            "slow-start",
            text!("lab.suggest.slowMod", "How long does {name} delay the start?", name = e.name),
            text!("lab.suggest.slowMod.why", "It seems to take the longest while the game starts."),
            format!("With and without {}", e.name),
            on_off(&e.name, &e.path),
            None,
        );
    }
    // The newest change is the one people have doubts about.
    let repo = Repo::new(ctx, &inst.id);
    let all = repo.all()?;
    let last = all.iter().rev().find(|s| s.changes.mods_added + s.changes.mods_updated > 0);
    if let Some((s, parent)) = last.and_then(|s| Some((s, s.parent.clone()?))) {
        let d = timeline::diff_of(ctx, &inst.id, &parent, &s.id, 0)?;
        let recent = d.items.iter().find(|i| i.kind == FileKind::Mods && matches!(i.op, ChangeOp::Added | ChangeOp::Updated));
        if let Some((i, path)) = recent.and_then(|i| Some((i, i.path_after.clone()?)))
            && lock.get(&path).is_some_and(|e| e.enabled)
        {
            let variants = if i.op == ChangeOp::Updated {
                let (old, new) = (i.version_before.clone().unwrap_or_default(), i.version_after.clone().unwrap_or_default());
                vec![
                    variant(format!("{} {old}", i.name), vec![Patch::Snapshot { id: parent }]),
                    variant(format!("{} {new}", i.name), vec![Patch::Snapshot { id: s.id.clone() }]),
                ]
            } else {
                on_off(&i.name, &path)
            };
            add(
                "recent",
                text!("lab.suggest.recent", "What did {name} change?", name = i.name),
                text!("lab.suggest.recent.why", "It is the last mod you added or updated."),
                format!("Effect of {}", i.name),
                variants,
                world.clone(),
            );
        }
    }
    Ok(out)
}

/// Versions that run on Java 21 or later: 1.20.5 and everything after it.
fn modern(mc: &str) -> bool {
    let mut n = mc.split(['.', '-', ' ']).map(|p| p.parse::<u32>().unwrap_or(0));
    let v = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    v >= (1, 20, 5)
}
