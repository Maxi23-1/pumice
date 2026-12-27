//! Settings that only apply while playing in one world or on one server.
//!
//! Before the game starts, the original values of the changed keys go into a file next to the
//! instance. That file is the promise to put them back: it is written before `options.txt` is
//! touched and deleted after the values are restored, so a crash or a power cut at any point only
//! delays the restoration until the next start.

use super::options::{self, Options};
use pumice_base::events::QuickPlay;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    /// Keys of `options.txt` with the values to use, written as the game writes them.
    pub options: BTreeMap<String, String>,
    pub memory: Option<MemoryChoice>,
    pub jvm_preset: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct TargetProfile {
    pub target: QuickPlay,
    pub profile: Profile,
}

type Stored = BTreeMap<String, Profile>;

fn key(t: &QuickPlay) -> String {
    match t {
        QuickPlay::World { folder } => format!("world:{folder}"),
        QuickPlay::Server { address } => format!("server:{}", address.trim().trim_end_matches(":25565").to_ascii_lowercase()),
        QuickPlay::Realm { id } => format!("realm:{id}"),
    }
}

fn target(key: &str) -> Option<QuickPlay> {
    let (kind, v) = key.split_once(':')?;
    let v = v.to_string();
    Some(match kind {
        "world" => QuickPlay::World { folder: v },
        "server" => QuickPlay::Server { address: v },
        "realm" => QuickPlay::Realm { id: v },
        _ => return None,
    })
}

fn stored(inst: &Instance) -> Stored {
    inst.ext.get("game").and_then(|g| g.get("profiles")).and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default()
}

pub fn list(inst: &Instance) -> Vec<TargetProfile> {
    stored(inst).into_iter().filter_map(|(k, profile)| Some(TargetProfile { target: target(&k)?, profile })).collect()
}

pub fn find(inst: &Instance, t: &QuickPlay) -> Option<Profile> {
    stored(inst).remove(&key(t))
}

/// `None` removes the profile.
pub fn set(ctx: &Ctx, instance: &str, t: &QuickPlay, profile: Option<Profile>) -> Result<Arc<Instance>> {
    if let Some(p) = &profile {
        for (k, v) in &p.options {
            options::check(k, v)?;
        }
    }
    let k = key(t);
    ctx.instances.try_update(instance, |i| {
        let mut all = stored(i);
        match profile {
            Some(p) if p != Profile::default() => {
                all.insert(k, p);
            }
            _ => {
                all.remove(&k);
            }
        }
        let game = i.ext.entry("game").or_insert_with(|| json!({}));
        if let Some(g) = game.as_object_mut() {
            g.insert("profiles".into(), serde_json::to_value(&all)?);
        }
        Ok(())
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct Overlay {
    session: String,
    target: Option<QuickPlay>,
    applied: BTreeMap<String, String>,
    /// `null` for keys that were not in the file.
    original: BTreeMap<String, Option<String>>,
}

fn overlay_file(ctx: &Ctx, instance: &str) -> PathBuf {
    ctx.paths.instance(instance).join("options-restore.json")
}

/// Put the values of a profile into `options.txt`.
pub fn apply(ctx: &Ctx, instance: &str, session: &str, t: &QuickPlay, values: &BTreeMap<String, String>) -> Result<()> {
    if values.is_empty() {
        return Ok(());
    }
    let file = options::path(ctx, instance);
    let mut o = Options::load(&file)?;
    let original = values.keys().map(|k| (k.clone(), o.get(k).map(str::to_string))).collect();
    let record = Overlay { session: session.into(), target: Some(t.clone()), applied: values.clone(), original };
    fsx::write_json(&overlay_file(ctx, instance), &record)?;
    for (k, v) in values {
        o.set(k, Some(v));
    }
    o.save(&file)
}

/// Put the original values back, if a record says so. Returns whether there was something to do.
///
/// A value the player changed in the game goes into the profile: that change was made for this
/// world, and would be lost otherwise.
pub fn restore(ctx: &Ctx, instance: &str) -> Result<bool> {
    let record = overlay_file(ctx, instance);
    let overlay: Overlay = match fsx::read_json_opt(&record) {
        Ok(Some(o)) => o,
        Ok(None) => return Ok(false),
        Err(e) => {
            // Without its content there is nothing to restore, and keeping it would fail forever.
            tracing::warn!(instance, "the record of changed options is unreadable: {e}");
            fsx::remove_all(&record)?;
            return Ok(false);
        }
    };
    let file = options::path(ctx, instance);
    let mut o = Options::load(&file)?;
    let mut changed = BTreeMap::new();
    for (k, applied) in &overlay.applied {
        let original = overlay.original.get(k).and_then(|v| v.as_deref());
        if let Some(now) = o.get(k).filter(|v| v != applied && Some(*v) != original) {
            changed.insert(k.clone(), now.to_string());
        }
        o.set(k, original);
    }
    // Do not create a file for an instance that never got that far.
    if file.exists() || !o.is_empty() {
        o.save(&file)?;
    }
    fsx::remove_all(&record)?;
    if let Some(t) = overlay.target.filter(|_| !changed.is_empty())
        && let Ok(inst) = ctx.instances.get(instance)
        && let Some(mut p) = find(&inst, &t)
    {
        p.options.extend(changed);
        set(ctx, instance, &t, Some(p))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Ctx, PathBuf, QuickPlay) {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        ctx.instances.create(Instance::new("a".into(), "A".into(), "1.20.1".into(), None)).unwrap();
        let file = options::path(&ctx, "a");
        std::fs::write(&file, "renderDistance:12\nfov:0.0\nmaxFps:120\n").unwrap();
        (d, ctx, file, QuickPlay::Server { address: "Play.Example.net:25565".into() })
    }

    #[test]
    fn restores_after_a_crash_of_the_launcher() {
        let (d, ctx, file, t) = setup();
        let before = std::fs::read_to_string(&file).unwrap();
        let p = Profile {
            options: [("renderDistance".into(), "6".into()), ("simulationDistance".into(), "5".into())].into(),
            ..Default::default()
        };
        set(&ctx, "a", &t, Some(p.clone())).unwrap();
        apply(&ctx, "a", "s1", &t, &p.options).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("renderDistance:6"));

        // The launcher dies here. Another one starts and finds the record.
        drop(ctx);
        let ctx = pumice_base::App::for_tests(d.path());
        assert!(restore(&ctx, "a").unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        assert!(!restore(&ctx, "a").unwrap(), "only once");
        assert_eq!(find(&ctx.instances.get("a").unwrap(), &t), Some(p));
    }

    #[test]
    fn dies_between_the_record_and_the_change() {
        let (_d, ctx, file, t) = setup();
        let before = std::fs::read_to_string(&file).unwrap();
        let values: BTreeMap<_, _> = [("renderDistance".to_string(), "6".to_string())].into();
        apply(&ctx, "a", "s1", &t, &values).unwrap();
        // As if options.txt had never been written.
        std::fs::write(&file, &before).unwrap();
        restore(&ctx, "a").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }

    #[test]
    fn changes_made_in_the_game_belong_to_the_profile() {
        let (_d, ctx, file, t) = setup();
        let p = Profile { options: [("renderDistance".into(), "6".into())].into(), ..Default::default() };
        set(&ctx, "a", &t, Some(p.clone())).unwrap();
        apply(&ctx, "a", "s1", &t, &p.options).unwrap();
        let text = std::fs::read_to_string(&file).unwrap().replace("renderDistance:6", "renderDistance:9").replace("fov:0.0", "fov:0.5");
        std::fs::write(&file, text).unwrap();
        restore(&ctx, "a").unwrap();
        let after = Options::load(&file).unwrap();
        assert_eq!((after.get("renderDistance"), after.get("fov")), (Some("12"), Some("0.5")), "other changes stay");
        let same_server = QuickPlay::Server { address: "play.example.net".into() };
        assert_eq!(find(&ctx.instances.get("a").unwrap(), &same_server).unwrap().options["renderDistance"], "9");
    }

    #[test]
    fn profiles_are_listed_and_removed() {
        let (_d, ctx, _, t) = setup();
        let w = QuickPlay::World { folder: "My World: 2".into() };
        set(&ctx, "a", &w, Some(Profile { jvm_preset: Some("balanced".into()), ..Default::default() })).unwrap();
        set(&ctx, "a", &t, Some(Profile { memory: Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 2048 }), ..Default::default() }))
            .unwrap();
        let l = list(&ctx.instances.get("a").unwrap());
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|p| p.target == w));
        set(&ctx, "a", &w, None).unwrap();
        assert_eq!(list(&ctx.instances.get("a").unwrap()).len(), 1);
        let bad = Profile { options: [("a:b".into(), "1".into())].into(), ..Default::default() };
        assert!(set(&ctx, "a", &w, Some(bad)).is_err());
    }
}
