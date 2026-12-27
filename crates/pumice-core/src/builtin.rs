//! Methods about the launcher itself, plus instances, settings and tasks.

use pumice_base::assets::{Asset, AssetRegistry, mime_of};
use pumice_base::events::Event;
use pumice_base::instance::{GameKind, InstallState, JavaChoice, Loader, Look, Overrides};
use pumice_base::prelude::*;
use pumice_base::settings::Settings;

#[derive(Deserialize, JsonSchema)]
struct IdParams {
    /// Instance id. The CLI also accepts the exact name.
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "InstanceDeleteParams")]
struct DeleteParams {
    /// Instance id. The CLI also accepts the exact name.
    id: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    permanent: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    os: String,
    arch: String,
    data_dir: PathBuf,
    /// Everything is kept next to the program.
    portable: bool,
    instances_dir: PathBuf,
    total_ram_mb: u64,
    cpu: String,
    cpu_threads: usize,
}

#[derive(Deserialize, JsonSchema)]
struct PatchParams {
    /// RFC 7396 merge patch. `null` resets a value to its default.
    patch: Value,
}

#[derive(Deserialize, JsonSchema)]
struct TaskIdParams {
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct WaitParams {
    id: String,
}

/// Fields that can be edited on an instance. Omitted fields stay as they are.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct UpdateInstance {
    id: String,
    name: Option<String>,
    java: Option<JavaChoice>,
    overrides: Option<Overrides>,
    look: Option<Look>,
    /// Empty string removes the instance from its group.
    group: Option<String>,
    tags: Option<Vec<String>>,
    /// Markdown.
    notes: Option<String>,
    pinned: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Duplicate {
    id: String,
    name: String,
    /// Leave out worlds, screenshots and logs.
    #[serde(default)]
    without_personal_data: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SetIcon {
    id: String,
    /// Image file to copy into the instance, or null to remove the icon. A full path, or a path inside the
    /// game folder such as `screenshots/2026-12-24_20.00.00.png`.
    path: Option<PathBuf>,
    /// The image itself in Base64, instead of a path. PNG, JPEG, WebP or GIF, 8 MB at most.
    #[serde(default)]
    data: Option<String>,
    /// `icon` (default) or `banner`.
    #[serde(default)]
    slot: IconSlot,
}

/// Larger pictures only cost memory: the interface makes them smaller before sending them.
const MAX_IMAGE: usize = 8 * 1024 * 1024;

/// What the first bytes say the picture is. The name somebody gives it is not enough.
fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return None,
    })
}

#[derive(Deserialize, JsonSchema, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum IconSlot {
    #[default]
    Icon,
    Banner,
}

#[derive(Deserialize, JsonSchema)]
struct OpenFolder {
    id: String,
    /// Path inside the game folder, for example `mods`. Defaults to the game folder.
    #[serde(default)]
    sub: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct DiskUsage {
    instance_bytes: u64,
    /// Bytes per top-level folder of the game folder.
    folders: Vec<FolderUsage>,
}

#[derive(Serialize, JsonSchema)]
struct FolderUsage {
    name: String,
    bytes: u64,
}

/// Create an empty instance record without installing anything. `game.create` is what users want.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct CreateRecord {
    name: String,
    mc_version: String,
    #[serde(default)]
    loader: Option<Loader>,
    #[serde(default)]
    game: GameKind,
}

enum Picture {
    File(PathBuf),
    Bytes(Vec<u8>),
}

/// Put an image into the folder of an instance and take the ones before it away. Returns its name.
fn place_image(dir: &Path, stem: &str, ext: &str, from: &Picture) -> Result<String> {
    // The time in the name makes the URL change, so the UI never shows a cached image.
    let name = format!("{stem}-{}.{ext}", now_ms());
    // First the new one: the file may be missing or unreadable, or be the current image itself.
    match from {
        Picture::File(from) => fsx::copy_file(from, &dir.join(&name)).with_ctx(|| format!("Copying {}", from.display())).map(drop)?,
        Picture::Bytes(b) => fsx::write_atomic(&dir.join(&name), b)?,
    }
    for e in std::fs::read_dir(dir)?.flatten() {
        let old = e.file_name();
        if old.to_string_lossy().starts_with(&format!("{stem}-")) && old != name.as_str() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(name)
}

pub fn register(r: &mut Registry) {
    r.add("app.info", Scope::Basic, "Version, platform, data folder and hardware summary.", |ctx, _: NoParams| async move {
        let hw = fsx::blocking(|| Ok(hardware())).await?;
        Ok(AppInfo {
            version: pumice_base::VERSION.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            data_dir: ctx.paths.root().to_path_buf(),
            portable: ctx.paths.is_portable(),
            instances_dir: ctx.paths.instances().to_path_buf(),
            total_ram_mb: hw.0,
            cpu: hw.1,
            cpu_threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
        })
    });

    // ---- settings -------------------------------------------------------------------------
    r.add("settings.get", Scope::SettingsRead, "Read every launcher setting.", |ctx, _: NoParams| async move {
        Ok((*ctx.settings.get()).clone())
    });
    r.add(
        "settings.update",
        Scope::SettingsWrite,
        "Change settings with a JSON merge patch and return the new settings.",
        |ctx, p: PatchParams| async move {
            let s = ctx.settings.patch(&p.patch)?;
            ctx.events.emit(Event::SettingsChanged);
            Ok::<Settings, Error>((*s).clone())
        },
    );

    // ---- tasks ----------------------------------------------------------------------------
    r.add("tasks.list", Scope::Basic, "List running and recently finished tasks.", |ctx, _: NoParams| async move { Ok(ctx.tasks.list()) });
    r.add("tasks.get", Scope::Basic, "Read one task.", |ctx, p: TaskIdParams| async move { ctx.tasks.get(&p.id) }).task = false;
    r.add("tasks.wait", Scope::Basic, "Wait for a task to finish and return its final state.", |ctx, p: WaitParams| async move {
        ctx.tasks.wait(&p.id).await
    })
    .task = false;
    r.add("tasks.cancel", Scope::Basic, "Ask a running task to stop.", |ctx, p: TaskIdParams| async move {
        ctx.tasks.cancel(&p.id)?;
        Ok(Ok_::Yes)
    });
    r.add("tasks.clear", Scope::Basic, "Forget finished tasks.", |ctx, _: NoParams| async move {
        ctx.tasks.clear_finished();
        Ok(Ok_::Yes)
    });

    // ---- instances ------------------------------------------------------------------------
    r.add("instances.list", Scope::InstancesRead, "List instances, most recently played first.", |ctx, _: NoParams| async move {
        let c = ctx.clone();
        fsx::blocking(move || Ok(c.instances.list().iter().map(|i| (**i).clone()).collect::<Vec<Instance>>())).await
    });
    r.add("instances.get", Scope::InstancesRead, "Read one instance.", |ctx, p: IdParams| async move {
        Ok((*ctx.instances.find(&p.id)?).clone())
    });
    r.add(
        "instances.createRecord",
        Scope::InstancesWrite,
        "Create an instance record without installing files. Use game.create to create and install.",
        |ctx, p: CreateRecord| async move {
            let mut i = Instance::new(String::new(), p.name, p.mc_version, p.loader);
            i.game = p.game;
            Ok((*ctx.instances.create(i)?).clone())
        },
    );
    r.add(
        "instances.update",
        Scope::InstancesWrite,
        "Edit name, look, group, tags, notes, Java and overrides.",
        |ctx, p: UpdateInstance| async move {
            let i = ctx.instances.try_update(&ctx.instances.find(&p.id)?.id, |i| {
                if let Some(v) = p.name {
                    if v.trim().is_empty() {
                        return Err(Error::invalid("The instance needs a name"));
                    }
                    i.name = v.trim().to_string();
                }
                if let Some(v) = p.java {
                    i.java = v
                }
                if let Some(v) = p.overrides {
                    i.overrides = v
                }
                if let Some(v) = p.look {
                    i.look = v
                }
                if let Some(v) = p.group {
                    i.group = (!v.trim().is_empty()).then(|| v.trim().to_string())
                }
                if let Some(v) = p.tags {
                    i.tags = v
                }
                if let Some(v) = p.notes {
                    i.notes = v
                }
                if let Some(v) = p.pinned {
                    i.pinned = v
                }
                Ok(())
            })?;
            Ok((*i).clone())
        },
    );
    r.add(
        "instances.delete",
        Scope::InstancesWrite,
        "Move an instance, worlds included, to the system trash.",
        |ctx, p: DeleteParams| async move {
            let id = ctx.instances.find(&p.id)?.id.clone();
            if ctx.tasks.busy("", &id) {
                return Err(Error::conflict("Something is still working on this instance"));
            }
            // Also games that are starting, and those that another window of the launcher follows.
            if pumice_game::launch::running(&ctx).await?.iter().any(|g| g.instance == id) {
                return Err(pumice_game::launch::session::running_error());
            }
            pumice_base::hooks::not_running(&ctx, &id)?;
            let c = ctx.clone();
            fsx::blocking(move || c.instances.delete(&id, p.permanent)).await?;
            Ok(Ok_::Yes)
        },
    )
    .destructive();
    r.add(
        "instances.duplicate",
        Scope::InstancesWrite,
        "Copy an instance. Mods are shared on disk where the file system allows it.",
        |ctx, p: Duplicate| async move {
            let src = ctx.instances.find(&p.id)?;
            let mut copy = (*src).clone();
            copy.id = ctx.instances.free_id(&p.name);
            copy.name = p.name.clone();
            copy.created_at = now_ms();
            (copy.last_played, copy.play_time_secs, copy.launches) = (None, 0, 0);
            copy.state = InstallState::NotInstalled;
            copy.pinned = false;
            let (from, to) = (ctx.paths.instance(&src.id), ctx.paths.instance(&copy.id));
            let ready = src.state;
            let id = copy.id.clone();
            ctx.instances.create(copy)?;
            let spec = TaskSpec::new("instance.duplicate", text!("task.instance.duplicate", "Copying {name}", name = src.name))
                .subject(id.clone());
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, _t| async move {
                let personal = p.without_personal_data;
                fsx::blocking(move || {
                    fsx::copy_dir_filtered(&from, &to, &|rel| {
                        let s = rel.to_string_lossy().replace('\\', "/");
                        let skip = s == "instance.json"
                            || s == "timeline"
                            || s == "minecraft/logs"
                            || (personal && matches!(s.as_str(), "minecraft/saves" | "minecraft/screenshots" | "minecraft/crash-reports"));
                        !skip
                    })
                })
                .await?;
                let i = ctx.instances.update(&id, |i| i.state = ready)?;
                Ok((*i).clone())
            }))
        },
    );
    r.add(
        "instances.setImage",
        Scope::InstancesWrite,
        "Set or remove the icon or banner of an instance from an image file.",
        |ctx, p: SetIcon| async move {
            let id = ctx.instances.find(&p.id)?.id.clone();
            let stem = match p.slot {
                IconSlot::Icon => "icon",
                IconSlot::Banner => "banner",
            };
            let dir = ctx.paths.instance(&id);
            let value = match (p.data, p.path) {
                (None, None) => None,
                (Some(data), _) => {
                    use base64::{Engine, engine::general_purpose::STANDARD};
                    let too_big = || Error::invalid("This picture is too large").hint("Use one of less than 8 MB.");
                    if data.len() > MAX_IMAGE * 4 / 3 + 4 {
                        return Err(too_big());
                    }
                    let bytes = STANDARD.decode(data.trim()).map_err(|_| Error::invalid("This picture could not be read"))?;
                    let ext = image_kind(&bytes).ok_or_else(|| Error::invalid("Use a PNG, JPEG, WebP or GIF image"))?;
                    let name = fsx::blocking(move || place_image(&dir, stem, ext, &Picture::Bytes(bytes))).await?;
                    Some(format!("file:{name}"))
                }
                (None, Some(path)) => {
                    let path = if path.is_absolute() { path } else { fsx::safe_join(&ctx.paths.game_dir(&id), &path.to_string_lossy())? };
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
                        return Err(Error::invalid("Use a PNG, JPEG, WebP or GIF image"));
                    }
                    let name = fsx::blocking(move || place_image(&dir, stem, &ext, &Picture::File(path))).await?;
                    Some(format!("file:{name}"))
                }
            };
            let i = ctx.instances.update(&id, |i| match p.slot {
                IconSlot::Icon => i.look.icon = value,
                IconSlot::Banner => i.look.banner = value,
            })?;
            Ok((*i).clone())
        },
    );
    r.add("instances.openFolder", Scope::System, "Open the folder of an instance in the file manager.", |ctx, p: OpenFolder| async move {
        let id = ctx.instances.find(&p.id)?.id.clone();
        let base = ctx.paths.game_dir(&id);
        let dir = if p.sub.is_empty() { base } else { fsx::safe_join(&base, &p.sub)? };
        std::fs::create_dir_all(&dir)?;
        fsx::open_path(&dir)?;
        Ok(Ok_::Yes)
    });
    r.add(
        "instances.diskUsage",
        Scope::InstancesRead,
        "Measure how much disk space an instance uses, by folder.",
        |ctx, p: IdParams| async move {
            let id = ctx.instances.find(&p.id)?.id.clone();
            let (root, game) = (ctx.paths.instance(&id), ctx.paths.game_dir(&id));
            fsx::blocking(move || {
                let mut folders = vec![];
                for e in std::fs::read_dir(&game)?.flatten() {
                    let bytes = if e.path().is_dir() { fsx::dir_size(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
                    folders.push(FolderUsage { name: e.file_name().to_string_lossy().into_owned(), bytes });
                }
                folders.sort_by_key(|f| std::cmp::Reverse(f.bytes));
                Ok(DiskUsage { instance_bytes: fsx::dir_size(&root), folders })
            })
            .await
        },
    );
    r.add(
        "instances.reload",
        Scope::InstancesRead,
        "Read the instances and the settings again after outside changes, such as those of the command line.",
        |ctx, _: NoParams| {
            fsx::blocking(move || {
                if ctx.settings.reload() {
                    ctx.events.emit(Event::SettingsChanged);
                }
                ctx.instances.reload();
                Ok(Ok_::Yes)
            })
        },
    );
}

pub fn register_assets(a: &mut AssetRegistry) {
    // /instance/<id>/<file>: images stored next to instance.json.
    a.add("instance", |ctx, req| async move {
        let id = ctx.instances.get(req.seg(0)?)?.id.clone();
        let name = req.seg(1)?.to_string();
        if !(name.starts_with("icon-") || name.starts_with("banner-")) {
            return Err(Error::denied("Only instance images are served here"));
        }
        let path = fsx::safe_join(&ctx.paths.instance(&id), &name)?;
        let bytes = tokio::fs::read(&path).await?;
        Ok(Asset { mime: mime_of(&name), bytes, immutable: true })
    });
}

pub(crate) fn hardware() -> (u64, String) {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
    let kind = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()).with_cpu(CpuRefreshKind::nothing());
    let Ok(s) = System::new_with_specifics(kind) else { return (0, String::new()) };
    let cpu = s.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
    (s.total_memory() / 1024 / 1024, cpu)
}

#[cfg(test)]
mod tests {
    use crate::Pumice;
    use pumice_base::paths::Paths;
    use pumice_base::prelude::*;

    fn open(dir: &Path) -> Pumice {
        let p = Pumice::open(Paths::at(dir)).unwrap();
        p.ctx.instances.create(Instance::new("a".into(), "A".into(), "1.21.1".into(), None)).unwrap();
        p
    }

    #[tokio::test]
    async fn a_bad_image_keeps_the_old_one() {
        let d = tempfile::tempdir().unwrap();
        let p = open(d.path());
        let home = p.ctx.paths.instance("a");
        let image = d.path().join("one.png");
        std::fs::write(&image, "one").unwrap();
        let set = |path: &Path| p.call("instances.setImage", json!({ "id": "a", "path": path }));
        let icon = |v: Value| home.join(v["look"]["icon"].as_str().unwrap().strip_prefix("file:").unwrap());
        let first = icon(set(&image).await.unwrap());
        assert!(set(&d.path().join("missing.png")).await.is_err());
        assert_eq!(std::fs::read(&first).unwrap(), b"one");

        // The current image as the source of the next one.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let second = icon(set(&first).await.unwrap());
        assert_eq!(std::fs::read(&second).unwrap(), b"one");
        assert!(second != first && !first.exists());
    }

    #[tokio::test]
    async fn deleting_an_instance_is_careful() {
        let d = tempfile::tempdir().unwrap();
        let p = open(d.path());
        let playing = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let on = playing.clone();
        pumice_base::hooks::on_in_use(&p.ctx, move |_, _| on.load(std::sync::atomic::Ordering::SeqCst));
        let delete = |permanent: bool| p.call("instances.delete", json!({ "id": "a", "permanent": permanent }));
        assert_eq!(delete(true).await.unwrap_err().key.as_deref(), Some("error.game.running"));
        playing.store(false, std::sync::atomic::Ordering::SeqCst);

        fsx::TRASH_REFUSES.lock().push(d.path().to_path_buf());
        let e = p.call("instances.delete", json!({ "id": "a" })).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::TrashUnavailable);
        assert!(p.ctx.instances.get("a").is_ok() && p.ctx.paths.game_dir("a").is_dir());
        delete(true).await.unwrap();
        assert!(!p.ctx.paths.instance("a").exists());
    }
}
