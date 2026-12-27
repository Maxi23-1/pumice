//! Reading and changing what level.dat (and, since 26.1, its side files) say about a world.

use super::{OVERWORLD, STAGING, World, recover, saves_dir};
use crate::nbt::store::Located;
use crate::nbt::{Compound, NbtFile, Tag};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    fn from_id(v: i64) -> Option<Self> {
        [Self::Survival, Self::Creative, Self::Adventure, Self::Spectator].get(usize::try_from(v).ok()?).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    const ALL: [(Self, &'static str); 4] =
        [(Self::Peaceful, "peaceful"), (Self::Easy, "easy"), (Self::Normal, "normal"), (Self::Hard, "hard")];
    fn from_tag(t: &Tag) -> Option<Self> {
        match t {
            Tag::String(s) => Self::ALL.iter().find(|(_, n)| *s == **n).map(|(d, _)| *d),
            t => Self::ALL.get(usize::try_from(t.as_i64()?).ok()?).map(|(d, _)| *d),
        }
    }
    fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}

/// What a list of worlds shows.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfo {
    pub instance: String,
    /// Folder name inside `saves`. Identifies the world.
    pub folder: String,
    pub name: String,
    /// Game version it was last saved with. Unknown before 1.9.
    pub version: Option<String>,
    pub data_version: Option<i32>,
    #[serde(default)]
    pub snapshot: bool,
    pub game_mode: Option<GameMode>,
    pub difficulty: Option<Difficulty>,
    pub hardcore: bool,
    pub cheats: bool,
    pub modded: bool,
    pub last_played: Option<i64>,
    /// Asset address of icon.png.
    pub icon: Option<String>,
    /// Open in a game right now.
    pub open: bool,
    /// Why level.dat cannot be read. `worlds.repair` may help.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldDetails {
    pub info: WorldInfo,
    /// Text, because JavaScript numbers cannot hold every seed.
    pub seed: Option<String>,
    pub difficulty_locked: bool,
    /// Ticks since the world began, counting only played time.
    pub time: Option<i64>,
    /// Ticks shown by the sun. A day has 24,000.
    pub day_time: Option<i64>,
    pub raining: bool,
    pub thundering: bool,
    pub spawn: Option<WorldSpawn>,
    /// Names of the server software and loaders that saved it.
    pub brands: Vec<String>,
    /// Folder layout introduced in 26.1.
    pub new_layout: bool,
    pub dimensions: Vec<String>,
    pub players: Vec<WorldPlayer>,
    pub datapacks_enabled: Vec<String>,
    pub datapacks_disabled: Vec<String>,
    pub gamerules: Vec<Gamerule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorldSpawn {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub dimension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldPlayer {
    /// UUID with dashes, usable as `player` in `nbt.*`. Null for the owner of a world that only
    /// stores them in level.dat.
    pub id: Option<String>,
    /// From the instance's user cache, when known.
    pub name: Option<String>,
    /// The player of the single-player world.
    pub owner: bool,
    pub game_mode: Option<GameMode>,
    pub health: Option<f64>,
    pub food: Option<i64>,
    pub level: Option<i64>,
    pub position: Option<[f64; 3]>,
    pub dimension: Option<String>,
    pub last_seen: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameruleKind {
    Bool,
    Int,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Gamerule {
    /// `keepInventory`, or `minecraft:keep_inventory` in newer worlds.
    pub name: String,
    pub value: String,
    pub kind: GameruleKind,
}

/// Fields of `worlds.setSettings`. Only what is present changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldPatch {
    pub difficulty: Option<Difficulty>,
    pub difficulty_locked: Option<bool>,
    /// Default mode of the world, and the mode of its owner.
    pub game_mode: Option<GameMode>,
    pub cheats: Option<bool>,
    pub hardcore: Option<bool>,
    pub day_time: Option<i64>,
    pub raining: Option<bool>,
    pub thundering: Option<bool>,
}

fn data(file: &NbtFile) -> Result<&Compound> {
    file.compound()?.compound("Data").ok_or_else(|| Error::corrupt("level.dat has no \"Data\" section"))
}

fn data_mut(file: &mut NbtFile) -> Result<&mut Compound> {
    file.compound_mut()?.compound_mut("Data").ok_or_else(|| Error::corrupt("level.dat has no \"Data\" section"))
}

/// Worlds of an instance, the most recent first. Reads one small file per world.
pub fn list(ctx: &App, instance: &str) -> Result<Vec<WorldInfo>> {
    let id = ctx.instances.find(instance)?.id.clone();
    let saves = saves_dir(ctx, &id);
    let entries = || std::fs::read_dir(&saves).into_iter().flatten().flatten();
    for left in entries().filter(|e| e.file_name().to_string_lossy().starts_with(STAGING)) {
        if let Err(e) = recover(&saves, &left.path()) {
            tracing::warn!("{} has to wait: {e}", left.path().display());
        }
    }
    let mut out = vec![];
    for e in entries() {
        let Ok(folder) = e.file_name().into_string() else { continue };
        if folder.starts_with(STAGING) || !e.path().is_dir() {
            continue;
        }
        let w = World { instance: id.clone(), folder, dir: e.path() };
        if w.level_file().is_file() || w.dir.join("level.dat_old").is_file() {
            out.push(info(&w));
        }
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Never fails: an unreadable level.dat is reported in `problem`.
pub fn info(w: &World) -> WorldInfo {
    match NbtFile::load(&w.level_file()).and_then(|f| data(&f).map(|d| info_from(w, d))) {
        Ok(i) => i,
        Err(e) => {
            let mut i = info_from(w, &Compound::new());
            i.last_played = fsx::mtime_ms(&w.level_file()).or_else(|| fsx::mtime_ms(&w.dir));
            i.problem = Some(e.message);
            i
        }
    }
}

fn info_from(w: &World, d: &Compound) -> WorldInfo {
    let new = d.compound("difficulty_settings");
    let version = d.compound("Version");
    WorldInfo {
        instance: w.instance.clone(),
        folder: w.folder.clone(),
        name: d.str("LevelName").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| w.folder.clone()),
        version: version.and_then(|v| v.str("Name")),
        data_version: d.int("DataVersion").and_then(|v| v.try_into().ok()),
        snapshot: version.and_then(|v| v.bool("Snapshot")).unwrap_or(false),
        game_mode: d.int("GameType").and_then(GameMode::from_id),
        difficulty: new.and_then(|n| n.get("difficulty")).or_else(|| d.get("Difficulty")).and_then(Difficulty::from_tag),
        hardcore: new.and_then(|n| n.bool("hardcore")).or_else(|| d.bool("hardcore")).unwrap_or(false),
        cheats: d.bool("allowCommands").unwrap_or(false),
        modded: d.bool("WasModded").unwrap_or(false),
        last_played: d.int("LastPlayed").filter(|t| *t > 0),
        icon: fsx::mtime_ms(&w.dir.join("icon.png")).map(|t| crate::asset_url("world-icon", &[&w.instance, &w.folder], t)),
        open: w.is_open(),
        problem: None,
    }
}

/// The `data` section of `data/minecraft/<name>.dat`, when the world has it.
fn side_file(w: &World, name: &str) -> Option<Compound> {
    let file = NbtFile::load(&side_path(w, name)).ok()?;
    file.compound().ok()?.compound("data").cloned()
}

fn side_path(w: &World, name: &str) -> PathBuf {
    w.dir.join("data/minecraft").join(format!("{name}.dat"))
}

pub fn details(ctx: &App, w: &World) -> Result<WorldDetails> {
    let file = NbtFile::load(&w.level_file())
        .map_err(|e| if e.hint.is_some() { e } else { e.hint("Open the world health check to try the older copy of level.dat.") })?;
    let d = data(&file)?;
    let weather = side_file(w, "weather");
    let weather = weather.as_ref().unwrap_or(d);
    let clocks = side_file(w, "world_clocks");
    let time = d.int("Time");
    let packs = |key: &str| -> Vec<String> {
        let list = d.compound("DataPacks").and_then(|p| p.list(key));
        list.map(strings).unwrap_or_default()
    };
    Ok(WorldDetails {
        info: info_from(w, d),
        seed: seed(w, d).map(|s| s.to_string()),
        difficulty_locked: d
            .compound("difficulty_settings")
            .and_then(|n| n.bool("locked"))
            .or_else(|| d.bool("DifficultyLocked"))
            .unwrap_or(false),
        time,
        day_time: clocks.and_then(|c| c.compound(OVERWORLD)?.int("total_ticks")).or_else(|| d.int("DayTime")).or(time),
        raining: weather.bool("raining").unwrap_or(false),
        thundering: weather.bool("thundering").unwrap_or(false),
        spawn: spawn(d),
        brands: d.list("ServerBrands").map(strings).unwrap_or_default(),
        new_layout: w.is_new_layout(),
        dimensions: w.dimensions().into_iter().map(|d| d.id).collect(),
        players: players(ctx, w, d),
        datapacks_enabled: packs("Enabled"),
        datapacks_disabled: packs("Disabled"),
        gamerules: gamerules(w, d),
    })
}

pub(super) fn strings(l: &crate::nbt::List) -> Vec<String> {
    l.items().iter().filter_map(|t| if let Tag::String(s) = t { Some(s.to_str().into_owned()) } else { None }).collect()
}

fn seed(w: &World, d: &Compound) -> Option<i64> {
    side_file(w, "world_gen_settings")
        .and_then(|s| s.int("seed"))
        .or_else(|| d.compound("WorldGenSettings")?.int("seed"))
        .or_else(|| d.int("RandomSeed"))
}

fn spawn(d: &Compound) -> Option<WorldSpawn> {
    if let Some(s) = d.compound("spawn")
        && let Some(Tag::IntArray(p)) = s.get("pos")
        && let [x, y, z] = p[..]
    {
        return Some(WorldSpawn { x, y, z, dimension: s.str("dimension").unwrap_or_else(|| OVERWORLD.into()) });
    }
    let n = |k: &str| d.int(k).and_then(|v| i32::try_from(v).ok());
    Some(WorldSpawn { x: n("SpawnX")?, y: n("SpawnY")?, z: n("SpawnZ")?, dimension: OVERWORLD.into() })
}

/// Spawn and the last position of every player, for deciding which chunks matter.
pub(super) fn landmarks(ctx: &App, w: &World) -> Result<Vec<(String, i32, i32)>> {
    let file = NbtFile::load(&w.level_file())?;
    let d = data(&file)?;
    let mut out: Vec<_> = spawn(d).map(|s| (s.dimension, s.x, s.z)).into_iter().collect();
    for p in players(ctx, w, d) {
        if let Some([x, _, z]) = p.position {
            out.push((p.dimension.unwrap_or_else(|| OVERWORLD.into()), x as i32, z as i32));
        }
    }
    Ok(out)
}

fn uuid_text(ints: &[i32]) -> Option<String> {
    let [a, b, c, d] = ints else { return None };
    let h = format!("{a:08x}{b:08x}{c:08x}{d:08x}");
    Some(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

/// UUID of the single-player owner.
fn owner_id(d: &Compound) -> Option<String> {
    if let Some(Tag::IntArray(a)) = d.get("singleplayer_uuid") {
        return uuid_text(a);
    }
    let p = d.compound("Player")?;
    if let Some(Tag::IntArray(a)) = p.get("UUID") {
        return uuid_text(a);
    }
    // Before 1.16 it was two longs.
    let (hi, lo) = (p.int("UUIDMost")?, p.int("UUIDLeast")?);
    uuid_text(&[(hi >> 32) as i32, hi as i32, (lo >> 32) as i32, lo as i32])
}

fn players(ctx: &App, w: &World, d: &Compound) -> Vec<WorldPlayer> {
    #[derive(Deserialize)]
    struct Cached {
        name: String,
        uuid: String,
    }
    let names: Vec<Cached> = fsx::read_json_opt(&ctx.paths.game_dir(&w.instance).join("usercache.json")).ok().flatten().unwrap_or_default();
    let owner = owner_id(d);
    let make = |id: Option<String>, p: &Compound, seen: Option<i64>, is_owner: bool| WorldPlayer {
        name: id.as_ref().and_then(|id| names.iter().find(|c| c.uuid.eq_ignore_ascii_case(id)).map(|c| c.name.clone())),
        owner: is_owner,
        game_mode: p.int("playerGameType").and_then(GameMode::from_id),
        health: p.float("Health"),
        food: p.int("foodLevel"),
        level: p.int("XpLevel"),
        position: p.list("Pos").and_then(|l| match l.items() {
            [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
            _ => None,
        }),
        dimension: match p.get("Dimension") {
            Some(Tag::String(s)) => Some(s.to_str().into_owned()),
            Some(t) => Some(match t.as_i64() {
                Some(-1) => super::NETHER.into(),
                Some(1) => super::END.into(),
                Some(0) | None => OVERWORLD.into(),
                Some(n) => format!("DIM{n}"),
            }),
            None => None,
        },
        last_seen: seen,
        id,
    };
    let mut out = vec![];
    // Until 26.1 the owner in level.dat wins over their file.
    let in_level = d.compound("Player");
    if let Some(p) = in_level {
        out.push(make(owner.clone(), p, d.int("LastPlayed"), true));
    }
    for (id, path) in w.player_files() {
        let is_owner = owner.as_deref() == Some(&id);
        if is_owner && in_level.is_some() {
            continue;
        }
        if let Ok(f) = NbtFile::load(&path)
            && let Ok(p) = f.compound()
        {
            out.push(make(Some(id), p, fsx::mtime_ms(&path), is_owner));
        }
    }
    out.sort_by_key(|p| (!p.owner, std::cmp::Reverse(p.last_seen)));
    out
}

fn gamerules(w: &World, d: &Compound) -> Vec<Gamerule> {
    // `game_rules` inside level.dat was used briefly before 26.1 moved it out.
    let side = side_file(w, "game_rules");
    let Some(rules) = side.as_ref().or_else(|| d.compound("game_rules")).or_else(|| d.compound("GameRules")) else {
        return vec![];
    };
    let mut out: Vec<_> = rules
        .iter()
        .filter_map(|(k, v)| {
            let (value, kind) = match v {
                Tag::Byte(b) => ((*b != 0).to_string(), GameruleKind::Bool),
                Tag::String(s) => {
                    let s = s.to_str().into_owned();
                    let kind = match s.as_str() {
                        "true" | "false" => GameruleKind::Bool,
                        s if s.parse::<i64>().is_ok() => GameruleKind::Int,
                        _ => GameruleKind::Text,
                    };
                    (s, kind)
                }
                other => (other.as_i64()?.to_string(), GameruleKind::Int),
            };
            Some(Gamerule { name: k.to_str().into_owned(), value, kind })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub(super) fn edit_level(ctx: &App, w: &World, label: &str, f: impl FnOnce(&mut Compound) -> Result<()>) -> Result<()> {
    Located::in_world(w.clone(), w.level_file(), None).edit(ctx, label, |doc| f(data_mut(doc)?)).map(drop)
}

fn edit_side(ctx: &App, w: &World, name: &str, label: &str, f: impl FnOnce(&mut Compound) -> Result<()>) -> Result<()> {
    Located::in_world(w.clone(), side_path(w, name), None).edit(ctx, label, |doc| f(doc.compound_mut()?.compound_or_new("data"))).map(drop)
}

pub fn rename(ctx: &App, w: &World, name: &str) -> Result<()> {
    edit_level(ctx, w, "Rename the world", |d| {
        d.set("LevelName", name);
        Ok(())
    })
}

pub fn set_settings(ctx: &App, w: &World, p: &WorldPatch) -> Result<()> {
    let weather = side_path(w, "weather").is_file();
    let clocks = side_path(w, "world_clocks").is_file();
    edit_level(ctx, w, "World settings", |d| {
        if let Some(v) = p.cheats {
            d.set("allowCommands", v);
        }
        if let Some(m) = p.game_mode {
            d.set("GameType", m as i32);
            if let Some(owner) = d.compound_mut("Player") {
                owner.set("playerGameType", m as i32);
            }
        }
        if let Some(s) = d.compound_mut("difficulty_settings") {
            if let Some(v) = p.difficulty {
                s.set("difficulty", v.name());
            }
            if let Some(v) = p.difficulty_locked {
                s.set("locked", v);
            }
            if let Some(v) = p.hardcore {
                s.set("hardcore", v);
            }
        } else {
            if let Some(v) = p.difficulty {
                d.set("Difficulty", v as i8);
            }
            if let Some(v) = p.difficulty_locked {
                d.set("DifficultyLocked", v);
            }
            if let Some(v) = p.hardcore {
                d.set("hardcore", v);
            }
        }
        if !clocks && let Some(v) = p.day_time {
            d.set("DayTime", v);
        }
        if !weather {
            set_weather(d, p);
        }
        Ok(())
    })?;
    if weather && (p.raining.is_some() || p.thundering.is_some()) {
        edit_side(ctx, w, "weather", "Weather", |d| {
            set_weather(d, p);
            Ok(())
        })?;
    }
    if clocks && let Some(v) = p.day_time {
        edit_side(ctx, w, "world_clocks", "Time of day", |d| {
            d.compound_or_new(OVERWORLD).set("total_ticks", v);
            Ok(())
        })?;
    }
    // Since 26.1 the owner only exists as a player file. Earlier the copy in level.dat is used.
    if let Some(m) = p.game_mode {
        let file = NbtFile::load(&w.level_file())?;
        let d = data(&file)?;
        if d.compound("Player").is_none()
            && let Some(path) = owner_id(d).and_then(|id| w.player_file(&id).ok())
        {
            Located::in_world(w.clone(), path, None).edit(ctx, "Game mode", |doc| {
                doc.compound_mut()?.set("playerGameType", m as i32);
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn set_weather(d: &mut Compound, p: &WorldPatch) {
    if let Some(v) = p.raining {
        d.set("raining", v);
    }
    if let Some(v) = p.thundering {
        d.set("thundering", v);
        // Thunder without rain has no effect.
        if v {
            d.set("raining", true);
        }
    }
}

pub fn set_gamerule(ctx: &App, w: &World, name: &str, value: &str) -> Result<()> {
    let label = format!("Game rule {name}");
    if side_path(w, "game_rules").is_file() {
        return edit_side(ctx, w, "game_rules", &label, |rules| set_rule(rules, name, value, true));
    }
    edit_level(ctx, w, &label, |d| {
        if d.contains("game_rules") {
            return set_rule(d.compound_or_new("game_rules"), name, value, true);
        }
        set_rule(d.compound_or_new("GameRules"), name, value, false)
    })
}

/// `typed` rules are bytes and ints with namespaced names; older ones are text.
fn set_rule(rules: &mut Compound, name: &str, value: &str, typed: bool) -> Result<()> {
    let value = value.trim();
    let name = if typed && !name.contains(':') { format!("minecraft:{name}") } else { name.to_string() };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_-:./".contains(c)) {
        return Err(Error::invalid(format!("\"{name}\" is not a game rule name")));
    }
    let flag = match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    let number = value.parse::<i32>().ok();
    let expected = |what: &str| Error::invalid(format!("{name} takes {what}, not \"{value}\""));
    let new = match rules.get(&name) {
        Some(Tag::Byte(_)) => Tag::from(flag.ok_or_else(|| expected("true or false"))?),
        Some(Tag::Int(_)) => Tag::from(number.ok_or_else(|| expected("a whole number"))?),
        Some(Tag::String(old)) => {
            let old = old.to_str();
            if matches!(&*old, "true" | "false") && flag.is_none() {
                return Err(expected("true or false"));
            }
            if old.parse::<i64>().is_ok() && number.is_none() {
                return Err(expected("a whole number"));
            }
            Tag::from(value)
        }
        Some(_) => return Err(Error::unsupported(format!("{name} has a value this launcher does not understand"))),
        // The game only stores every rule after its first save, so a new name can be right.
        None => match (typed, flag, number) {
            (true, Some(b), _) => Tag::from(b),
            (true, _, Some(n)) => Tag::from(n),
            (false, Some(_), _) | (false, _, Some(_)) => Tag::from(value),
            _ => return Err(expected("true, false or a whole number")),
        },
    };
    rules.set(&name, new);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn reads_old_and_new_worlds() {
        let (_d, ctx, id) = testing::app();
        let old = testing::old_world(&ctx, &id, "old");
        testing::new_world(&ctx, &id, "new");
        std::fs::create_dir_all(saves_dir(&ctx, &id).join("not a world")).unwrap();
        std::fs::create_dir_all(saves_dir(&ctx, &id).join("broken")).unwrap();
        std::fs::write(saves_dir(&ctx, &id).join("broken/level.dat"), b"").unwrap();
        let l = list(&ctx, "Test").unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(l.iter().filter(|w| w.problem.is_some()).count(), 1);
        let n = l.iter().find(|w| w.folder == "new").unwrap();
        assert_eq!((n.name.as_str(), n.version.as_deref()), ("New World", Some("26.2")));
        assert_eq!((n.game_mode, n.difficulty), (Some(GameMode::Creative), Some(Difficulty::Peaceful)));

        let d = details(&ctx, &old).unwrap();
        assert_eq!(d.seed.as_deref(), Some("-51259934204568831"));
        assert_eq!((d.day_time, d.info.difficulty), (Some(49000), Some(Difficulty::Normal)));
        assert_eq!(d.spawn.unwrap().z, -8);
        assert_eq!(d.players.len(), 1);
        assert_eq!(d.players[0].id.as_deref(), Some("00000001-0000-0002-0000-000300000004"));
        let d = details(&ctx, &World::find(&ctx, &id, "new").unwrap()).unwrap();
        assert_eq!((d.seed.as_deref(), d.day_time), (Some("42"), Some(22651)));
        assert!(d.new_layout && d.players[0].owner);
        assert_eq!(d.gamerules[0], Gamerule { name: "minecraft:keep_inventory".into(), value: "false".into(), kind: GameruleKind::Bool });
    }

    #[test]
    fn settings_and_rules_in_both_layouts() {
        let (_d, ctx, id) = testing::app();
        let patch = WorldPatch {
            difficulty: Some(Difficulty::Hard),
            hardcore: Some(true),
            cheats: Some(true),
            game_mode: Some(GameMode::Spectator),
            day_time: Some(6000),
            thundering: Some(true),
            ..Default::default()
        };
        for w in [testing::old_world(&ctx, &id, "old"), testing::new_world(&ctx, &id, "new")] {
            set_settings(&ctx, &w, &patch).unwrap();
            let d = details(&ctx, &w).unwrap();
            assert_eq!(d.info.difficulty, Some(Difficulty::Hard));
            assert!(d.info.hardcore && d.info.cheats && d.raining && d.thundering);
            assert_eq!((d.info.game_mode, d.day_time), (Some(GameMode::Spectator), Some(6000)));
            assert_eq!(d.players[0].game_mode, Some(GameMode::Spectator));
            assert!(w.dir.join("level.dat_old").is_file());
            let rule = if d.new_layout { "keep_inventory" } else { "keepInventory" };
            set_gamerule(&ctx, &w, rule, "true").unwrap();
            assert!(set_gamerule(&ctx, &w, rule, "5").is_err());
            assert!(set_gamerule(&ctx, &w, "bad name", "true").is_err());
            let rules = details(&ctx, &w).unwrap().gamerules;
            assert_eq!(rules.iter().find(|r| r.name.ends_with(rule)).unwrap().value, "true");
        }
    }

    #[test]
    fn undo_steps_back_and_notices_later_saves() {
        let (_d, ctx, id) = testing::app();
        let w = testing::old_world(&ctx, &id, "w");
        let original = std::fs::read(w.level_file()).unwrap();
        let loc = Located::in_world(w.clone(), w.level_file(), None);
        rename(&ctx, &w, "One").unwrap();
        rename(&ctx, &w, "Two").unwrap();
        rename(&ctx, &w, "Two").unwrap();
        assert_eq!(loc.backups(&ctx).len(), 2, "no backup for a change that changes nothing");
        loc.undo(&ctx, false).unwrap();
        assert_eq!(info(&w).name, "One");
        // The game saves the world in between.
        let mut f = NbtFile::load(&w.level_file()).unwrap();
        data_mut(&mut f).unwrap().set("Time", 1i64);
        f.save(&w.level_file()).unwrap();
        assert_eq!(loc.undo(&ctx, false).unwrap_err().code, ErrorCode::Conflict);
        loc.undo(&ctx, true).unwrap();
        assert_eq!(std::fs::read(w.level_file()).unwrap(), original);
        assert!(loc.undo(&ctx, true).is_err());
    }
}
