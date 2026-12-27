//! What one variant does differently.

use pumice_base::content::DISABLED;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_content::install::{Pick, install_exact};
use pumice_game::tuning::options::{self as keys, Options};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Patch {
    /// Switch files such as `mods/sodium.jar` on and off.
    Mods {
        #[serde(default)]
        enable: Vec<String>,
        #[serde(default)]
        disable: Vec<String>,
    },
    /// JVM preset, own options, or both.
    Jvm {
        #[serde(default)]
        preset: Option<String>,
        #[serde(default)]
        args: Option<Vec<String>>,
    },
    Memory {
        memory: MemoryChoice,
    },
    /// Keys of `options.txt` as the game writes them.
    Options {
        values: BTreeMap<String, String>,
    },
    /// Another version of a mod, or a mod that is not installed.
    #[serde(rename_all = "camelCase")]
    Version {
        provider: String,
        project_id: String,
        version_id: String,
    },
    /// Start from an older point of the history instead of the present.
    Snapshot {
        id: String,
    },
}

/// Set keys of `options.txt`. With `soft`, only keys that the file has, or all when there is no
/// file yet: old versions do not know all of them.
pub async fn options(ctx: &Ctx, instance: &str, values: &BTreeMap<String, String>, soft: bool) -> Result<()> {
    let (c, i, values) = (ctx.clone(), instance.to_string(), values.clone());
    fsx::blocking(move || {
        let file = keys::path(&c, &i);
        let mut o = Options::load(&file)?;
        let fresh = o.is_empty();
        for (k, v) in &values {
            keys::check(k, v)?;
            if !soft || fresh || o.get(k).is_some() {
                o.set(k, Some(v));
            }
        }
        o.save(&file)
    })
    .await
}

fn switch(ctx: &Ctx, instance: &str, enable: &[String], disable: &[String]) -> Result<()> {
    let game = ctx.paths.game_dir(instance);
    for (paths, on) in [(enable, true), (disable, false)] {
        for p in paths {
            let p = p.trim_end_matches(DISABLED);
            let live = fsx::safe_join(&game, p)?;
            let off = fsx::safe_join(&game, &format!("{p}{DISABLED}"))?;
            let (from, to) = if on { (&off, &live) } else { (&live, &off) };
            if to.is_file() && !from.exists() {
                continue;
            }
            if !from.is_file() {
                return Err(
                    Error::not_found(format!("{p} is not installed")).hint("Change the experiment: a mod it uses was removed or renamed.")
                );
            }
            fsx::rename_retry(from, to).with_ctx(|| format!("Switching {p}"))?;
        }
    }
    Ok(())
}

/// Make the changes in an instance. `Snapshot` is up to the caller, which has to do it first.
pub async fn apply(ctx: &Ctx, instance: &str, patches: &[Patch], task: &TaskCtx) -> Result<()> {
    for p in patches {
        task.check()?;
        match p {
            Patch::Snapshot { .. } => {}
            Patch::Mods { enable, disable } => {
                let (c, i, e, d) = (ctx.clone(), instance.to_string(), enable.clone(), disable.clone());
                fsx::blocking(move || switch(&c, &i, &e, &d)).await?;
                pumice_content::scan::scan(ctx, instance).await?;
            }
            Patch::Jvm { preset, args } => {
                ctx.instances.update(instance, |i| {
                    if let Some(p) = preset {
                        i.overrides.jvm_preset = Some(p.clone());
                    }
                    if let Some(a) = args {
                        i.overrides.jvm_args = Some(a.clone());
                    }
                })?;
            }
            Patch::Memory { memory } => {
                ctx.instances.update(instance, |i| i.overrides.memory = Some(memory.clone()))?;
            }
            Patch::Options { values } => options(ctx, instance, values, false).await?,
            Patch::Version { provider, project_id, version_id } => {
                let pick = Pick { provider: provider.clone(), project_id: project_id.clone(), version_id: version_id.clone() };
                install_exact(ctx, instance, vec![pick], task).await?;
            }
        }
    }
    Ok(())
}
