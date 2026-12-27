//! `tuning.*`: memory, JVM options and game settings that fit the computer.

pub mod hardware;
pub mod options;
pub mod presets;
pub mod profiles;
pub mod recommend;
pub mod settings;

use crate::install::Plan;
use crate::java::Need;
use crate::meta;
use crate::platform::{Arch, Platform};
use hardware::Hardware;
use presets::{Env, Flag, Preset};
use profiles::{Profile, TargetProfile};
use pumice_base::events::QuickPlay;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use recommend::{Facts, Heap};

/// The choice for one launch.
pub struct Tuned {
    /// Memory and preset options, in the order Java gets them.
    pub args: Vec<String>,
    pub info: Recommendation,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    /// `null` when the user's own options or Mojang's defaults decide.
    pub heap: Option<Heap>,
    /// The preset in use, with `auto` already resolved.
    pub preset: Preset,
    /// `G1`, `ZGC`, `Serial`, `Parallel` or another collector.
    pub collector: String,
    pub java: u32,
    pub flags: Vec<Flag>,
    pub reasons: Vec<Text>,
    pub warnings: Vec<Text>,
    pub hardware: Hardware,
}

pub struct Request<'a> {
    pub inst: &'a Instance,
    pub plan: Option<&'a Plan>,
    pub java: u32,
    pub arch: Arch,
    pub released_ms: i64,
    pub profile: Option<&'a Profile>,
}

/// JVM options written by the user: the instance's own, or the launcher's defaults.
pub fn user_jvm_args(ctx: &Ctx, inst: &Instance) -> Vec<String> {
    let list = inst.overrides.jvm_args.clone().unwrap_or_else(|| ctx.settings.get().game.jvm_args.clone());
    list.into_iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

/// Work out memory and options. Reads the `mods` folder, `options.txt` and past sessions, so call
/// it off the async runtime.
pub fn resolve(ctx: &Ctx, r: &Request) -> Tuned {
    let settings = ctx.settings.get();
    let platform = Platform::current().with_arch(r.arch);
    let hw = Hardware::read(false);
    let memory = r.profile.and_then(|p| p.memory.clone()).or(r.inst.overrides.memory.clone()).unwrap_or(settings.game.memory.clone());
    let preset =
        r.profile.and_then(|p| p.jvm_preset.as_deref()).or(r.inst.overrides.jvm_preset.as_deref()).unwrap_or(&settings.game.jvm_preset);
    let mut preset = Preset::parse(preset);
    let user = user_jvm_args(ctx, r.inst);

    let mut facts = Facts {
        total_mb: hw.total_mb,
        available_mb: hw.available_mb,
        is_32bit: r.arch == Arch::X86,
        released_ms: r.released_ms,
        concurrent: false,
        low_memory: matches!(preset, Preset::LowMemory | Preset::Potato),
        ..Default::default()
    };
    (facts.mods, facts.mods_mb) = mods(&ctx.paths.game_dir(&r.inst.id).join("mods"));
    facts.packs_mb = packs(ctx, &r.inst.id);
    if let Some((live, n)) = past_sessions(ctx, &r.inst.id) {
        (facts.live_mb, facts.sessions) = (Some(live), n);
    }

    let mut reasons = vec![];
    let env = |heap_mb: u32| Env::new(&platform, r.java, heap_mb, hw.threads, hw.available_mb);
    let fixed = match &memory {
        MemoryChoice::Fixed { min_mb, max_mb } => Some(Heap { min_mb: (*min_mb).min(*max_mb).max(64), max_mb: (*max_mb).max(256) }),
        MemoryChoice::Auto => None,
    };
    if preset == Preset::Auto {
        // The size decides the collector and the collector decides the size: guess, then correct.
        let guess = fixed.clone().map_or_else(|| recommend::heap(&facts).heap.max_mb, |h| h.max_mb);
        let (p, why) = recommend::choose(&env(guess), hw.total_mb);
        preset = p;
        facts.low_memory = matches!(p, Preset::LowMemory | Preset::Potato);
        reasons.push(why);
    }
    facts.concurrent = preset == Preset::LowLatency && env(4096).good_zgc();

    let (mut heap, mut warnings) = match fixed {
        Some(h) => {
            let w = recommend::check_fixed(&facts, h.max_mb);
            reasons.push(text!("tuning.reason.fixed", "You set the memory to {mb} MB.", mb = h.max_mb));
            (Some(h), w)
        }
        None => {
            let a = recommend::heap(&facts);
            reasons.extend(a.reasons);
            (Some(a.heap), a.warnings)
        }
    };

    let mut flags = presets::flags(preset, &env(heap.as_ref().map_or(2048, |h| h.max_mb)));
    if preset == Preset::VanillaDefault {
        let from_file: Vec<Flag> = r
            .plan
            .map(|p| meta::rules::select(&p.args.default_user_jvm, &platform, &meta::rules::no_features))
            .unwrap_or_default()
            .into_iter()
            .map(|a| Flag { arg: a.into(), why: text!("tuning.why.mojang", "Set by Mojang's launcher."), gc: true })
            .collect();
        let sizes_itself = !from_file.is_empty();
        if sizes_itself {
            flags = from_file;
        }
        if memory == MemoryChoice::Auto {
            reasons = vec![text!("tuning.reason.vanilla", "Memory and options are the ones Mojang chose for this version.")];
            // Files since 26.1 also limit the memory. Before that, the launcher gave 2 GB.
            heap = (!sizes_itself).then(|| Heap { min_mb: 512, max_mb: 2048.min(recommend::safe_max(hw.total_mb, facts.is_32bit)) });
        }
    }
    let flags = presets::without_conflicts(flags, &user);
    if let Some(own) = presets::collector(&user) {
        reasons.push(text!(
            "tuning.reason.ownCollector",
            "Your own options choose the {name} collector, so the preset leaves that part to you.",
            name = own
        ));
    }
    if presets::sets_heap(&user) {
        heap = None;
        warnings.clear();
        reasons.push(text!("tuning.reason.ownHeap", "Your own options set the memory size."));
    }

    let mut args = vec![];
    if let Some(h) = &heap {
        args.push(format!("-Xms{}m", h.min_mb));
        args.push(format!("-Xmx{}m", h.max_mb));
    }
    args.extend(flags.iter().map(|f| f.arg.clone()));
    let all: Vec<String> = args.iter().chain(&user).cloned().collect();
    // Java 8 picks Parallel on its own; newer versions pick G1.
    let collector = presets::collector(&all).unwrap_or(if r.java == 8 { "Parallel" } else { "G1" }).to_string();
    let info = Recommendation { heap, preset, collector, java: r.java, flags, reasons, warnings, hardware: hw };
    Tuned { args, info }
}

/// Number and size of the active mods. Only a directory listing.
fn mods(dir: &Path) -> (u32, u32) {
    let Ok(rd) = std::fs::read_dir(dir) else { return (0, 0) };
    let (mut n, mut bytes) = (0, 0);
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().to_ascii_lowercase().ends_with(".jar")
            && let Ok(m) = e.metadata()
        {
            n += 1;
            bytes += m.len();
        }
    }
    (n, (bytes >> 20) as u32)
}

/// Size of the resource packs that are switched on.
fn packs(ctx: &Ctx, instance: &str) -> u32 {
    let Ok(o) = options::Options::load(&options::path(ctx, instance)) else { return 0 };
    let list: Vec<String> = o.get("resourcePacks").and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    let dir = ctx.paths.game_dir(instance).join("resourcepacks");
    let bytes: u64 = list
        .iter()
        .filter_map(|p| fsx::safe_join(&dir, p.strip_prefix("file/").unwrap_or(p)).ok())
        .filter_map(|p| std::fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    (bytes >> 20) as u32
}

/// Highest live set of the last sessions, from the table that `pumice-insight` fills.
fn past_sessions(ctx: &Ctx, instance: &str) -> Option<(u32, u32)> {
    // Do not open a database that is not there yet, only to find it empty.
    if !ctx.paths.db().exists() {
        return None;
    }
    ctx.db
        .with(|c| {
            let known: i64 =
                c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'insight_sessions'", [], |r| r.get(0))?;
            if known == 0 {
                return Ok(None);
            }
            let mut q = c.prepare(
                "SELECT live_set FROM insight_sessions WHERE instance = ?1 AND live_set > 0 AND ready_at IS NOT NULL
                 AND mc_version = (SELECT mc_version FROM insight_sessions WHERE instance = ?1 ORDER BY started_at DESC LIMIT 1)
                 ORDER BY started_at DESC LIMIT 5",
            )?;
            let v: Vec<i64> = q.query_map([instance], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
            Ok(v.iter().max().map(|m| ((m >> 20) as u32, v.len() as u32)))
        })
        .unwrap_or_else(|e| {
            tracing::debug!("no past sessions: {e}");
            None
        })
}

async fn recommendation(ctx: &Ctx, inst: Arc<Instance>, target: Option<QuickPlay>) -> Result<Recommendation> {
    let plan = crate::install::load_plan(ctx, &inst.id).await?;
    let (need, released_ms) = match &plan {
        Some(p) => (p.need(), p.released_ms),
        None => {
            let m = meta::manifest(ctx).await?;
            let v = m.resolve(&inst.mc_version)?;
            (Need::new(v.java_major()), v.released_ms())
        }
    };
    let (rt, _) = crate::java::for_instance(ctx, &inst, need).await?;
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let profile = target.as_ref().and_then(|t| profiles::find(&inst, t));
        let java = rt.as_ref().map_or(need.major, |r| r.major);
        let req = Request { inst: &inst, plan: plan.as_ref(), java, arch: need.arch, released_ms, profile: profile.as_ref() };
        Ok(resolve(&ctx, &req).info)
    })
    .await
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PresetsParams {
    /// Show the options for the Java and memory of this instance. Without it, for Java 25.
    #[serde(default)]
    pub instance: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PresetInfo {
    pub id: Preset,
    pub title: Text,
    pub description: Text,
    /// Empty for `auto` and `custom`.
    pub flags: Vec<Flag>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecommendParams {
    pub instance: String,
    /// Apply the profile of this world or server.
    #[serde(default)]
    pub target: Option<QuickPlay>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetProfileParams {
    pub instance: String,
    /// The world or server the profile is for.
    pub target: QuickPlay,
    /// `null` removes the profile.
    #[serde(default)]
    pub profile: Option<Profile>,
}

pub fn register(r: &mut Registry) {
    r.add(
        "tuning.presets",
        Scope::Basic,
        "List the JVM presets, with every option they use and the reason for it.",
        |ctx, p: PresetsParams| async move {
            let (java, heap_mb) = match &p.instance {
                Some(i) => {
                    let rec = recommendation(&ctx, ctx.instances.find(i)?, None).await?;
                    (rec.java, rec.heap.map_or(2048, |h| h.max_mb))
                }
                None => (25, 4096),
            };
            let hw = Hardware::read(false);
            let env = Env::new(Platform::current(), java, heap_mb, hw.threads, hw.available_mb);
            Ok(presets::ALL
                .into_iter()
                .map(|id| PresetInfo {
                    id,
                    title: id.title(),
                    description: id.description(),
                    flags: if id == Preset::Auto { vec![] } else { presets::flags(id, &env) },
                })
                .collect::<Vec<_>>())
        },
    );
    r.add(
        "tuning.recommend",
        Scope::InstancesRead,
        "Memory, collector and JVM options a launch would use now, with the reasons.",
        |ctx, p: RecommendParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            recommendation(&ctx, inst, p.target).await
        },
    );
    r.add(
        "tuning.profiles",
        Scope::InstancesRead,
        "List the settings that only apply in certain worlds or servers.",
        |ctx, p: crate::InstanceParams| async move { Ok::<Vec<TargetProfile>, Error>(profiles::list(&*ctx.instances.find(&p.instance)?)) },
    );
    r.add("tuning.setProfile", Scope::InstancesWrite, "Set or remove the settings for one world or server. They apply when it is opened from Pumice, and are undone after the game closes.", |ctx, p: SetProfileParams| async move {
        let inst = ctx.instances.find(&p.instance)?;
        fsx::blocking(move || Ok(profiles::list(&*profiles::set(&ctx, &inst.id, &p.target, p.profile)?))).await
    });
    settings::register(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_layered() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        let mut inst = Instance::new("a".into(), "A".into(), "26.4.1".into(), None);
        ctx.instances.create(inst.clone()).unwrap();
        let run = |inst: &Instance, profile: Option<&Profile>| {
            resolve(&ctx, &Request { inst, plan: None, java: 25, arch: Arch::X64, released_ms: 1_790_000_000_000, profile })
        };
        let auto = run(&inst, None);
        assert!(auto.args[0].starts_with("-Xms") && auto.args[1].starts_with("-Xmx"));
        assert_ne!(auto.info.preset, Preset::Auto);
        assert!(!auto.info.reasons.is_empty());

        inst.overrides.memory = Some(MemoryChoice::Fixed { min_mb: 1024, max_mb: 2048 });
        inst.overrides.jvm_preset = Some("balanced".into());
        let t = run(&inst, None);
        assert_eq!(t.args[..2], ["-Xms1024m", "-Xmx2048m"]);
        assert_eq!(t.info.collector, "G1");

        let p = Profile {
            memory: Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 4096 }),
            jvm_preset: Some("throughput".into()),
            ..Default::default()
        };
        let t = run(&inst, Some(&p));
        assert!(t.args.contains(&"-Xmx4096m".to_string()));
        assert_eq!(t.info.collector, "Parallel");

        inst.overrides.jvm_args = Some(vec!["-Xmx3G".into(), "-XX:+UseShenandoahGC".into()]);
        let t = run(&inst, None);
        assert!(t.info.heap.is_none() && !t.args.iter().any(|a| a.starts_with("-Xm") || a.contains("G1")), "{:?}", t.args);
        assert_eq!(t.info.collector, "Shenandoah");
    }
}
