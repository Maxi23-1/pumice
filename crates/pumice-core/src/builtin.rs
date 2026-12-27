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

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    os: String,
    arch: String,
    data_dir: PathBuf,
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
    /// `icon` (default) or `banner`.
    #[serde(default)]
    slot: IconSlot,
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

pub fn register(r: &mut Registry) {
    r.add("app.info", Scope::Basic, "Version, platform, data folder and hardware summary.", |ctx, _: NoParams| async move {
        let hw = fsx::blocking(|| Ok(hardware())).await?;
        Ok(AppInfo {
            version: pumice_base::VERSION.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            data_dir: ctx.paths.root().to_path_buf(),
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
        |ctx, p: IdParams| async move {
            let id = ctx.instances.find(&p.id)?.id.clone();
            if ctx.tasks.busy("", &id) {
                return Err(Error::conflict("Something is still working on this instance"));
            }
            let c = ctx.clone();
            fsx::blocking(move || c.instances.delete(&id)).await?;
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
            let value = match p.path {
                None => None,
                Some(path) => {
                    let path = if path.is_absolute() { path } else { fsx::safe_join(&ctx.paths.game_dir(&id), &path.to_string_lossy())? };
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
                        return Err(Error::invalid("Use a PNG, JPEG, WebP or GIF image"));
                    }
                    let stem = match p.slot {
                        IconSlot::Icon => "icon",
                        IconSlot::Banner => "banner",
                    };
                    // The time in the name makes the URL change, so the UI never shows a cached image.
                    let name = format!("{stem}-{}.{ext}", now_ms());
                    let dir = ctx.paths.instance(&id);
                    let (n, d) = (name.clone(), dir.clone());
                    fsx::blocking(move || {
                        for e in std::fs::read_dir(&d)?.flatten() {
                            if e.file_name().to_string_lossy().starts_with(&format!("{stem}-")) {
                                let _ = std::fs::remove_file(e.path());
                            }
                        }
                        Ok(std::fs::copy(&path, d.join(n))?)
                    })
                    .await?;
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
        "Read the instances folder again after outside changes.",
        |ctx, _: NoParams| async move {
            ctx.instances.reload();
            Ok(Ok_::Yes)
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
