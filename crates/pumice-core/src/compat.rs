//! What the compatibility check of the content crate has to know from the crates above it.

use pumice_base::prelude::*;
use pumice_content::compat::learned::{Good, Trouble};
use pumice_content::compat::{Experience, Installed, Outside};
use pumice_game::install::load_plan;
use pumice_insight::learned;

pub fn outside() -> Outside {
    Outside {
        installed: Some(Arc::new(|ctx, inst| Box::pin(async move { installed(&ctx, &inst).await }))),
        experience: Some(Arc::new(experience)),
    }
}

/// The jars an instance starts with. `None` until it is installed.
async fn installed(ctx: &Ctx, inst: &Instance) -> Result<Option<Installed>> {
    let Some(plan) = load_plan(ctx, &inst.id).await? else { return Ok(None) };
    let java = pumice_game::java::for_instance(ctx, inst, plan.need()).await?.0;
    let meta = ctx.paths.meta();
    let mut jars: Vec<PathBuf> = plan
        .classpath
        .iter()
        .chain(&plan.required)
        .map(|f| meta.join(&f.path))
        .filter(|p| p.extension().is_some_and(|e| e == "jar"))
        .collect();
    // Forge and NeoForge find some of their own files by themselves.
    if let Some(l) = &inst.loader {
        let of = |group: &str, name: &str, version: &str, tail: &str| {
            meta.join(format!("libraries/{group}/{name}/{version}/{name}-{version}{tail}.jar"))
        };
        match l.kind.as_str() {
            "neoforge" => {
                jars.push(of("net/neoforged", "neoforge", &l.version, "-universal"));
                jars.push(of("net/neoforged", "forge", &l.version, "-universal"));
            }
            "forge" => {
                let full =
                    if l.version.starts_with(&inst.mc_version) { l.version.clone() } else { format!("{}-{}", inst.mc_version, l.version) };
                jars.push(of("net/minecraftforge", "forge", &full, "-universal"));
                for name in ["fmlcore", "javafmllanguage", "lowcodelanguage", "mclanguage"] {
                    jars.push(of("net/minecraftforge", name, &full, ""));
                }
            }
            _ => {}
        }
    }
    let jars = fsx::blocking(move || Ok(jars.into_iter().filter(|p| p.is_file()).collect())).await?;
    Ok(Some(Installed { jars, java: Some(java.map_or(plan.java_major, |j| j.major)) }))
}

fn experience(ctx: &App, inst: &Instance) -> Result<Experience> {
    Ok(Experience {
        good: learned::good(ctx, inst)?
            .into_iter()
            .map(|g| Good { files: g.files.into_iter().collect(), times: g.times, last: g.last })
            .collect(),
        bad: learned::bad(ctx, inst)?.into_iter().map(|b| Trouble { files: b.files, at: b.at, tested: b.tested }).collect(),
    })
}
