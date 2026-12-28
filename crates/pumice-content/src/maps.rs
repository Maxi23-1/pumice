//! Maps from a catalogue, unpacked as worlds of an instance.
//!
//! A world opens in its own version of the game and in newer ones, never in older ones, so the version
//! is looked at twice: what the catalogue says before the download, and what the world itself says
//! before it is put in its place.

use crate::downloads::{self, ManualFile};
use crate::model::*;
use crate::source::{self, VersionQuery};
use pumice_base::content::ContentKind;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use pumice_base::zipx;
use pumice_worlds::nbt::NbtFile;
use pumice_worlds::worlds::level::WorldInfo;
use pumice_worlds::worlds::{manage, saves_dir};
use std::cmp::Reverse;
use std::io::{Read, Seek};

/// Archives inside the archive that are looked into. Real ones have the map, and perhaps its textures.
const INNER: usize = 8;

/// `26.4.1` to numbers. None for snapshots and other names.
fn release(v: &str) -> Option<Vec<u32>> {
    let mut nums = v.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>()?;
    nums.resize(4.max(nums.len()), 0);
    Some(nums)
}

/// Whether a game can open a world of any of these versions. None when they do not say.
pub fn opens(worlds: &[String], game: &str) -> Option<bool> {
    let game = release(game)?;
    let mut known = worlds.iter().filter_map(|w| release(w)).peekable();
    known.peek()?;
    Some(known.any(|w| w <= game))
}

/// The version to install: one that opens first, made for a game as near as possible, then stable and new.
pub fn choose(list: &[Version], game: &str) -> Option<Version> {
    let have = release(game);
    let near = |v: &Version| v.game_versions.iter().filter_map(|w| release(w)).filter(|w| have.as_ref().is_none_or(|h| w <= h)).max();
    let fits = |v: &Version| opens(&v.game_versions, game).unwrap_or(true);
    list.iter().filter(|v| !v.files.is_empty()).min_by_key(|v| (!fits(v), Reverse(near(v)), v.channel, Reverse(v.published_at))).cloned()
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallWorldParams {
    pub instance: String,
    pub provider: String,
    /// Id or slug.
    pub project_id: String,
    /// Leave out to get the best version for the instance.
    #[serde(default)]
    pub version_id: Option<String>,
    /// Go ahead although the map was made for a newer version of the game.
    #[serde(default)]
    pub force: bool,
    /// The file has to be downloaded by a person in the browser: wait until it appears.
    #[serde(default)]
    pub by_hand: bool,
    /// Folder to look in with `byHand`. Defaults to the Downloads folder.
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

/// A map from a catalogue that is in an instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MapRecord {
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    /// Folders of its worlds.
    pub folders: Vec<String>,
    pub added_at: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MapsParams {
    pub instance: String,
}

fn record_file(ctx: &App, instance: &str) -> PathBuf {
    ctx.paths.instance(instance).join("maps.json")
}

/// The maps whose worlds are still there.
pub fn list(ctx: &App, instance: &str) -> Result<Vec<MapRecord>> {
    let inst = ctx.instances.find(instance)?;
    let saves = saves_dir(ctx, &inst.id);
    let mut all: Vec<MapRecord> = fsx::read_json_opt(&record_file(ctx, &inst.id))?.unwrap_or_default();
    for m in &mut all {
        m.folders.retain(|f| saves.join(f).join("level.dat").exists());
    }
    all.retain(|m| !m.folders.is_empty());
    Ok(all)
}

fn too_new(title: &str, needs: &str, inst: &Instance) -> Error {
    Error::conflict(format!("{title} was made with Minecraft {needs}, and {} uses {}", inst.name, inst.mc_version))
        .key("error.content.newerWorld")
        .hint("Older versions of the game cannot open newer worlds, or break them. Choose an instance with that version.")
        .details(json!({ "minecraft": needs }))
}

fn wrong_archive(name: &str) -> Error {
    Error::unsupported(format!("{name} is not a .zip file, and only those can be unpacked"))
        .key("error.content.mapArchive")
        .hint("Download it from its page, unpack it with another program and import the folder in Worlds.")
}

fn bedrock(name: &str) -> Error {
    Error::unsupported(format!("{name} is a world of the Bedrock Edition, which this game cannot open")).key("error.content.bedrockWorld")
}

/// What the name of a file already tells.
fn check_name(name: &str) -> Result<()> {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" => Err(wrong_archive(name)),
        "mcworld" | "mctemplate" | "mcpack" | "mcaddon" => Err(bedrock(name)),
        _ => Ok(()),
    }
}

/// Start to install a map. The result of the task is the list of worlds it brought.
pub async fn install(ctx: &Ctx, p: InstallWorldParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let s = source::get(ctx, &p.provider)?;
    let card = s.cards(ctx, std::slice::from_ref(&p.project_id)).await?.into_iter().next();
    let card = card.ok_or_else(|| Error::not_found(format!("{} is not on {}", p.project_id, p.provider)))?;
    if !card.kinds.contains(&ContentKind::World) {
        return Err(Error::invalid(format!("{} is not a map", card.title)));
    }
    let v = match &p.version_id {
        Some(id) => s.exact(ctx, &[(card.project_id.clone(), id.clone())]).await?.pop().ctx("This version does not exist any more")?,
        None => {
            let list = s.versions(ctx, &card.project_id, &VersionQuery::default()).await?;
            choose(&list, &inst.mc_version).ok_or_else(|| Error::not_found(format!("{} has no files", card.title)))?
        }
    };
    let file = v.primary().ctx("This version has no files")?.clone();
    check_name(&file.name)?;
    if !p.force && opens(&v.game_versions, &inst.mc_version) == Some(false) {
        let first = v.game_versions.iter().filter_map(|g| Some((release(g)?, g))).min();
        return Err(too_new(&card.title, first.map_or("", |(_, g)| g), &inst));
    }
    if file.url.is_none() && !p.by_hand {
        return Err(source::blocked(&v));
    }
    let wanted = p.by_hand.then(|| ManualFile::of(&v).ctx("Nothing tells which file it is")).transpose()?;
    let folder = if p.by_hand { Some(p.folder.clone().map_or_else(downloads::folder, Ok)?) } else { None };

    let title = text!("task.content.installWorld", "Adding {name} to {instance}", name = card.title.clone(), instance = inst.name.clone());
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("content.installWorld", title).subject(&inst.id), move |ctx, task| async move {
        let work = Scratch(ctx.paths.tmp().join(format!("map-{}-{}", std::process::id(), now_ms())));
        std::fs::create_dir_all(&work.0)?;
        // A world at the top of the archive takes the name of the file.
        let zip = work.0.join(format!("{}.zip", fsx::sanitize_filename(&card.title)));
        let from = match (&wanted, &folder) {
            (Some(w), Some(dir)) => {
                task.stage(text!("task.content.awaitFile", "Download {name} in the browser", name = w.name.clone()));
                let found = downloads::wait(dir, std::slice::from_ref(w), &task).await?;
                found.into_iter().next().ctx("The file did not appear in the Downloads folder")?.1
            }
            _ => {
                task.stage(text!("task.content.download", "Downloading"));
                let d: Download = s.prepare(&ctx, &v).await?;
                source::check_hosts(&d, &s.download_hosts())?;
                if d.hash.is_none() && !s.unsigned() {
                    return Err(Error::denied(format!("{} has no checksum, so it cannot be verified", file.name)));
                }
                ctx.net.fetch_all(vec![Download { dest: zip.clone(), ..d }], &task.phase(0.0, 0.8)).await?;
                zip.clone()
            }
        };
        task.stage(text!("task.content.unpack", "Unpacking"));
        let (c, i, t, force) = (ctx.clone(), inst.clone(), task.phase(0.8, 1.0), p.force);
        let name = card.title.clone();
        let worlds = fsx::blocking(move || {
            if from != zip {
                std::fs::hard_link(&from, &zip).or_else(|_| std::fs::copy(&from, &zip).map(|_| ()))?;
            }
            let made = unpack(&c, &i, &zip, &file.name, &name, force, &t)?;
            remember(&c, &i.id, &v, &made)?;
            Ok(made)
        })
        .await?;
        ctx.events.emit(Event::WorldsChanged { instance: inst.id.clone() });
        Ok(worlds)
    }))
}

/// Taken away when the work ends, however it ends.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn remember(ctx: &App, instance: &str, v: &Version, worlds: &[WorldInfo]) -> Result<()> {
    let mut all = list(ctx, instance)?;
    all.push(MapRecord {
        provider: v.provider.clone(),
        project_id: v.project_id.clone(),
        version_id: v.id.clone(),
        folders: worlds.iter().map(|w| w.folder.clone()).collect(),
        added_at: now_ms(),
    });
    fsx::write_json(&record_file(ctx, instance), &all)
}

/// Put every world of an archive in the instance. `name` is what the archive was called by its author.
fn unpack(ctx: &App, inst: &Instance, zip: &Path, name: &str, title: &str, force: bool, task: &TaskCtx) -> Result<Vec<WorldInfo>> {
    let mut head = [0u8; 6];
    let n = std::fs::File::open(zip)?.read(&mut head)?;
    if head[..n].starts_with(b"Rar!") || head[..n].starts_with(b"7z\xBC\xAF") {
        return Err(wrong_archive(name));
    }
    let mut files = vec![zip.to_path_buf()];
    let mut archive = zipx::open(zip).map_err(|_| Error::corrupt(format!("{name} is damaged and cannot be opened")))?;
    let names: Vec<String> = archive.file_names().flatten().map(|n| n.into_owned()).collect();
    let mut newest = made_with(&mut archive)?;
    if !has_world(&names) {
        // Some authors pack the packed world again, next to a text or a resource pack.
        files.clear();
        let inside = zip.with_extension("inside");
        let packed = |n: &&String| n.to_ascii_lowercase().ends_with(".zip") && !n.starts_with("__MACOSX/");
        for (i, n) in names.iter().filter(packed).take(INNER).enumerate() {
            let into = inside.join(i.to_string());
            let at = into.join(fsx::sanitize_filename(n.rsplit(['/', '\\']).next().unwrap_or(n)));
            copy_entry(&mut archive, n, &at)?;
            let Ok(mut z) = zipx::open(&at) else { continue };
            let list: Vec<String> = z.file_names().flatten().map(|n| n.into_owned()).collect();
            if has_world(&list) {
                newest = newest.max(made_with(&mut z)?);
                files.push(at);
            }
        }
    }
    if files.is_empty() {
        let e = if names.iter().any(|n| n.ends_with("levelname.txt") || n.to_ascii_lowercase().ends_with(".mcworld")) {
            bedrock(name)
        } else if names.iter().any(|n| [".rar", ".7z"].iter().any(|x| n.to_ascii_lowercase().ends_with(x))) {
            wrong_archive(name)
        } else {
            Error::not_found(format!("There is no world inside {name}")).key("error.content.noWorld")
        };
        return Err(e);
    }
    if let (false, Some((_, v))) = (force, &newest)
        && opens(std::slice::from_ref(v), &inst.mc_version) == Some(false)
    {
        return Err(too_new(title, v, inst));
    }
    task.check()?;
    let mut out = vec![];
    for (i, f) in files.iter().enumerate() {
        let part = task.phase(i as f64 / files.len() as f64, (i + 1) as f64 / files.len() as f64);
        out.extend(manage::import(ctx, &inst.id, f, None, &part)?);
    }
    Ok(out)
}

/// Map makers like to paint the version: `§a1.20.4`.
fn plain(version: &str) -> String {
    let mut out = String::new();
    let mut chars = version.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Some programs write the folders of an archive with the wrong bar.
fn is_level(name: &str) -> bool {
    name.rsplit(['/', '\\']).next() == Some("level.dat")
}

fn has_world(names: &[String]) -> bool {
    names.iter().any(|n| is_level(n))
}

fn copy_entry<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str, to: &Path) -> Result<()> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut entry = zip.by_name(name)?;
    std::io::copy(&mut entry, &mut std::fs::File::create(to)?)?;
    Ok(())
}

/// The newest game that saved one of the worlds in an archive, as numbers and as written.
fn made_with<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<Option<(Vec<u32>, String)>> {
    let names: Vec<String> = zip.file_names().flatten().map(|n| n.into_owned()).collect();
    let mut newest = None;
    for n in names.iter().filter(|n| is_level(n)) {
        let Some(bytes) = zipx::read_entry(zip, n)? else { continue };
        // A level.dat that cannot be read is shown as a problem of the world later on.
        let Ok(f) = NbtFile::parse(&bytes) else { continue };
        let version = f.compound().ok().and_then(|c| c.compound("Data")?.compound("Version")?.str("Name")).map(|v| plain(&v));
        newest = newest.max(version.and_then(|v| Some((release(&v)?, v))));
    }
    Ok(newest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumice_worlds::nbt::{Compression, Tag, snbt};

    fn level(name: &str, version: &str) -> Vec<u8> {
        let text = format!("{{Data:{{LevelName:\"{name}\",DataVersion:3700,Version:{{Id:3700,Name:\"{version}\",Snapshot:0b}}}}}}");
        let Tag::Compound(c) = snbt::parse(&text).unwrap() else { panic!() };
        NbtFile::new(c, Compression::Gzip).to_bytes().unwrap()
    }

    fn pack(at: &Path, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut z = zipx::Writer::create(at).unwrap();
        for (n, b) in files {
            z.add_bytes(n, b).unwrap();
        }
        z.finish().unwrap();
        std::fs::read(at).unwrap()
    }

    #[test]
    fn worlds_come_out_of_any_archive() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let inst = ctx.instances.create(Instance::new("i".into(), "I".into(), "1.20.4".into(), None)).unwrap();
        let zip = dir.path().join("My map.zip");
        let go = |force| unpack(&ctx, &inst, &zip, "file.zip", "My map", force, &TaskCtx::silent());
        let names = |w: Vec<WorldInfo>| w.into_iter().map(|w| (w.folder, w.name)).collect::<Vec<_>>();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());

        pack(&zip, &[("level.dat", level("Top", "1.20.4")), ("region/r.0.0.mca", vec![])]);
        assert_eq!(names(go(false).unwrap()), [pair("My map", "Top")], "a world without a folder is called like the map");
        pack(
            &zip,
            &[("read me.txt", vec![1]), ("a/b/One/level.dat", level("One", "1.12.2")), ("a/b/Two/level.dat", level("Two", "1.20.1"))],
        );
        assert_eq!(names(go(false).unwrap()), [pair("One", "One"), pair("Two", "Two")], "two worlds, deep inside");

        let inner = pack(&dir.path().join("x.zip"), &[("Deep/level.dat", level("Deep", "1.20.4"))]);
        let other = pack(&dir.path().join("y.zip"), &[("pack.mcmeta", vec![1])]);
        pack(&zip, &[("maps/x.zip", inner), ("textures.zip", other)]);
        assert_eq!(names(go(false).unwrap()), [pair("Deep", "Deep")], "packed twice");

        pack(&zip, &[("W/level.dat", level("W", "§a26.1"))]);
        let e = go(false).unwrap_err();
        assert_eq!((e.code, e.key.as_deref()), (ErrorCode::Conflict, Some("error.content.newerWorld")));
        assert_eq!(names(go(true).unwrap()), [pair("W", "W")]);

        for (files, key) in [
            (vec![("db/MANIFEST", vec![1]), ("levelname.txt", vec![1])], "error.content.bedrockWorld"),
            (vec![("map.rar", vec![1])], "error.content.mapArchive"),
            (vec![("pack.mcmeta", vec![1])], "error.content.noWorld"),
        ] {
            pack(&zip, &files);
            assert_eq!(go(false).unwrap_err().key.as_deref(), Some(key));
        }
        std::fs::write(&zip, b"Rar!\x1a\x07\x00").unwrap();
        assert_eq!(go(false).unwrap_err().key.as_deref(), Some("error.content.mapArchive"));
        assert!(check_name("a.RAR").is_err() && check_name("a.mcworld").is_err() && check_name("a.zip").is_ok());
    }

    #[test]
    fn remembers_what_it_put_there() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let inst = ctx.instances.create(Instance::new("i".into(), "I".into(), "1.20.4".into(), None)).unwrap();
        let zip = dir.path().join("Map.zip");
        pack(&zip, &[("level.dat", level("Top", "1.20.4"))]);
        let made = unpack(&ctx, &inst, &zip, "f.zip", "Map", false, &TaskCtx::silent()).unwrap();
        remember(&ctx, "i", &version("1", &["1.20.4"], Channel::Release, 1), &made).unwrap();
        assert_eq!(list(&ctx, "i").unwrap()[0].folders, ["Map"]);
        std::fs::remove_dir_all(saves_dir(&ctx, "i").join("Map")).unwrap();
        assert!(list(&ctx, "i").unwrap().is_empty(), "a world that was deleted is not there");
    }

    fn version(id: &str, games: &[&str], channel: Channel, at: i64) -> Version {
        Version {
            provider: "x".into(),
            project_id: "p".into(),
            id: id.into(),
            name: id.into(),
            number: id.into(),
            channel,
            published_at: at,
            downloads: 0,
            game_versions: games.iter().map(|g| g.to_string()).collect(),
            loaders: vec![],
            environment: None,
            files: vec![VersionFile::default()],
            dependencies: vec![],
            changelog: None,
            url: None,
        }
    }

    #[test]
    fn the_best_file_for_a_game() {
        use Channel::*;
        let list = [
            version("new", &["26.1"], Release, 9),
            version("beta", &["1.21"], Beta, 8),
            version("mid", &["1.21"], Release, 7),
            version("old", &["1.16.5"], Release, 1),
        ];
        let pick = |g: &str| choose(&list, g).unwrap().id;
        assert_eq!([pick("26.4.1"), pick("1.21.4"), pick("1.18"), pick("1.8")], ["new", "mid", "old", "new"]);
        assert_eq!(pick("26w50a"), "new", "nothing is known about snapshots");
    }
}
