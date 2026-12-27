//! The `studio.*` methods.

use super::draft::{self, Draft, DraftInfo, Start};
use super::edit::{self, Animation, Texture};
use super::export;
use super::vanilla::{self, Layers};
use super::words::{self, Sounds, Texts, TextsParams};
use crate::formats::format_of;
use crate::paths::{Category, category};
use base64::Engine;
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioIdParams")]
pub struct IdParams {
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioCreateParams")]
pub struct CreateParams {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Defaults to the version of the instance.
    #[serde(default)]
    pub mc_version: Option<String>,
    /// Instance the pack is meant for.
    #[serde(default)]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioOpenParams")]
pub struct OpenParams {
    /// Full path of a zip or folder, or the name inside `resourcepacks` when an instance is given.
    pub path: String,
    #[serde(default)]
    pub instance: Option<String>,
    /// Name of the copy. Defaults to the name of the pack.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mc_version: Option<String>,
}

/// Fields left out stay as they are.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioUpdateParams")]
pub struct UpdateParams {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub mc_version: Option<String>,
    /// Also declare every other version with the same kind of files.
    #[serde(default)]
    pub wide: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioDeleteParams")]
pub struct DeleteParams {
    pub id: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioFile")]
pub struct TextureFile {
    /// Without `assets/`.
    pub path: String,
    pub category: Category,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioFiles")]
pub struct TextureFiles {
    /// All textures of the version and of the pack, sorted by path.
    pub textures: Vec<TextureFile>,
    /// Other changed files, such as texts and sounds.
    pub others: Vec<String>,
    /// Version whose files are shown. Null when there are none on this computer.
    pub version: Option<String>,
    pub exact: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioPathParams")]
pub struct PathParams {
    pub id: String,
    /// Such as `assets/minecraft/textures/block/stone.png`.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioSaveParams")]
pub struct SaveParams {
    pub id: String,
    pub path: String,
    /// The PNG file in base64.
    pub data: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioReplaceParams")]
pub struct ReplaceParams {
    pub id: String,
    /// Texture, sound or `pack.png`.
    pub path: String,
    /// Full path of a picture or sound on this computer.
    pub file: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioIconParams")]
pub struct IconParams {
    pub id: String,
    /// Draw this item as the icon, such as `minecraft/grass_block`.
    pub item: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioAnimateParams")]
pub struct AnimateParams {
    pub id: String,
    pub path: String,
    pub animation: Animation,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioResetParams")]
pub struct ResetParams {
    pub id: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "StudioReset")]
pub struct ResetResult {
    /// For `studio.restore`.
    pub token: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioRestoreParams")]
pub struct RestoreParams {
    pub id: String,
    pub token: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioTextParams")]
pub struct TextParams {
    pub id: String,
    pub language: String,
    pub key: String,
    /// Null for the original again.
    pub text: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioExportParams")]
pub struct ExportParams {
    pub id: String,
    /// Full path of the `.zip` to write. An existing file is replaced.
    pub path: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "StudioInstallParams")]
pub struct InstallParams {
    pub id: String,
    pub instance: String,
    /// Select it in the game, above the other packs.
    #[serde(default)]
    pub enable: bool,
}

/// Run something with the files of a draft, off the async threads.
async fn with<T: Send + 'static>(ctx: Ctx, id: String, f: impl FnOnce(&Ctx, &Draft, &Layers) -> Result<T> + Send + 'static) -> Result<T> {
    let order = vanilla::order(&ctx).await;
    fsx::blocking(move || {
        let d = draft::load(&ctx, &id)?;
        let l = Layers::of(&ctx, &d, order.as_deref())?;
        f(&ctx, &d, &l)
    })
    .await
}

/// The same for changes of one texture, answering with its new state.
async fn change(ctx: Ctx, id: String, path: String, f: impl FnOnce(&Layers, &str) -> Result<()> + Send + 'static) -> Result<Texture> {
    with(ctx, id, move |ctx, d, l| {
        f(l, &path)?;
        draft::touch(ctx, &d.id)?;
        edit::refresh_lent(ctx, l, &d.id, &path)?;
        edit::texture(ctx, l, &path)
    })
    .await
}

fn version(ctx: &Ctx, mc_version: Option<String>, instance: Option<&str>) -> Result<(String, Option<String>)> {
    let inst = instance.map(|i| ctx.instances.find(i)).transpose()?;
    let v = mc_version.or_else(|| inst.as_ref().map(|i| i.mc_version.clone()));
    Ok((v.ok_or_else(|| Error::invalid("Choose the game version of the pack"))?, inst.map(|i| i.id.clone())))
}

fn textures(l: &Layers) -> TextureFiles {
    let mut all: BTreeMap<String, bool> = BTreeMap::new();
    let mut moving = std::collections::HashSet::new();
    let is = |p: &str| p.starts_with("assets/") && p.ends_with(".png") && p.contains("/textures/");
    let mut others = vec![];
    let own = draft::changed(&l.folder);
    let game = l.vanilla.as_ref().map(|v| v.files.names()).unwrap_or_default();
    for (path, changed) in game.into_iter().map(|p| (p, false)).chain(own.into_iter().map(|p| (p, true))) {
        if let Some(png) = path.strip_suffix(".mcmeta").filter(|p| is(p)) {
            moving.insert(png.to_string());
        } else if is(&path) {
            let c = all.entry(path).or_default();
            *c |= changed;
        } else if changed {
            others.push(path);
        }
    }
    // Some of these files only say how a picture is stretched, which only concerns the interface.
    let textures = all
        .into_iter()
        .map(|(p, changed)| {
            let category = category(&p);
            let animated = category != Category::Gui && category != Category::Entity && moving.contains(&p);
            TextureFile { category, animated, changed, path: p.trim_start_matches("assets/").to_string() }
        })
        .collect();
    let v = l.vanilla.as_ref();
    TextureFiles { textures, others, version: v.map(|v| v.jar.version.clone()), exact: v.is_some_and(|v| v.exact) }
}

pub fn register(r: &mut Registry) {
    r.add("studio.list", Scope::ContentRead, "Texture packs being made, last edited first.", |ctx, _: NoParams| async move {
        fsx::blocking(move || Ok(draft::list(&ctx))).await
    });
    r.add("studio.get", Scope::ContentRead, "One texture pack being made.", |ctx, p: IdParams| async move {
        fsx::blocking(move || Ok::<DraftInfo, Error>(draft::info(&ctx, draft::load(&ctx, &p.id)?))).await
    });
    r.add(
        "studio.create",
        Scope::ContentWrite,
        "Start an empty texture pack for a version of the game.",
        |ctx, p: CreateParams| async move {
            fsx::blocking(move || {
                let (mc_version, instance) = version(&ctx, p.mc_version, p.instance.as_deref())?;
                let d = draft::create(&ctx, Start { name: p.name, description: p.description, mc_version, instance })?;
                Ok(draft::info(&ctx, d))
            })
            .await
        },
    );
    // The pack can be anywhere on the disk, so plugins may not choose it.
    r.add(
        "studio.open",
        Scope::System,
        "Copy an existing pack to edit it. The pack itself stays as it is.",
        |ctx, p: OpenParams| async move {
            fsx::blocking(move || {
                let (mc_version, instance) = version(&ctx, p.mc_version, p.instance.as_deref())?;
                let (file, original) = match &instance {
                    Some(i) if !Path::new(&p.path).is_absolute() => {
                        let name = p.path.strip_prefix("resourcepacks/").unwrap_or(&p.path);
                        let file = fsx::safe_join(&ctx.paths.game_dir(i).join("resourcepacks"), name)?;
                        let off = file.with_file_name(format!("{}.disabled", file.file_name().unwrap_or_default().to_string_lossy()));
                        (if file.exists() { file } else { off }, Some(name.to_string()))
                    }
                    _ => (PathBuf::from(&p.path), None),
                };
                let start = Start { name: p.name, description: String::new(), mc_version, instance };
                let mut d = draft::import(&ctx, &file, start)?;
                if original.is_some() {
                    d.original = original;
                    draft::save(&ctx, &mut d)?;
                }
                Ok(draft::info(&ctx, d))
            })
            .await
        },
    );
    r.add(
        "studio.update",
        Scope::ContentWrite,
        "Change the name, description or version of a texture pack.",
        |ctx, p: UpdateParams| async move {
            fsx::blocking(move || {
                let mut d = draft::load(&ctx, &p.id)?;
                if let Some(n) = p.name {
                    d.name = n.trim().to_string();
                }
                if let Some(t) = p.description {
                    d.description = t.trim().to_string();
                }
                if let Some(v) = p.mc_version {
                    d.format = format_of(&ctx, &v)?.format;
                    d.mc_version = v;
                }
                d.wide = p.wide.unwrap_or(d.wide);
                draft::save(&ctx, &mut d)?;
                Ok(draft::info(&ctx, d))
            })
            .await
        },
    );
    r.add(
        "studio.delete",
        Scope::ContentWrite,
        "Move a texture pack to the trash. Packs saved from it stay.",
        |ctx, p: DeleteParams| async move {
            fsx::blocking(move || draft::delete(&ctx, &p.id, p.permanent)).await?;
            Ok(Ok_::Yes)
        },
    )
    .destructive();
    r.add(
        "studio.files",
        Scope::ContentRead,
        "Every texture that can be edited, and what the pack changes.",
        |ctx, p: IdParams| async move { with(ctx, p.id, |_, _, l| Ok(textures(l))).await },
    );
    r.add("studio.texture", Scope::ContentRead, "Size, animation and use of one texture.", |ctx, p: PathParams| async move {
        with(ctx, p.id, move |ctx, _, l| edit::texture(ctx, l, &p.path)).await
    });
    r.add("studio.save", Scope::ContentWrite, "Save a painted texture.", |ctx, p: SaveParams| async move {
        change(ctx, p.id, p.path, move |l, path| {
            let bytes = base64::engine::general_purpose::STANDARD.decode(&p.data).map_err(|_| Error::invalid("Not a picture"))?;
            edit::save(l, path, &edit::decode(&bytes)?)
        })
        .await
    });
    r.add("studio.replace", Scope::System, "Use a picture or sound from this computer.", |ctx, p: ReplaceParams| async move {
        with(ctx, p.id, move |ctx, d, l| {
            if p.path.ends_with(".ogg") {
                words::set_sound(l, &p.path, &p.file)?;
            } else {
                edit::import(l, &p.path, &p.file)?;
                edit::refresh_lent(ctx, l, &d.id, &p.path)?;
            }
            draft::touch(ctx, &d.id)?;
            Ok(Ok_::Yes)
        })
        .await
    });
    r.add("studio.icon", Scope::ContentWrite, "Use a drawn item as the icon of the pack.", |ctx, p: IconParams| async move {
        with(ctx, p.id, move |ctx, d, l| {
            let (namespace, id) = p.item.split_once('/').unwrap_or(("minecraft", &p.item));
            let what = pumice_game::icons::Item { namespace: namespace.into(), id: id.into(), ..Default::default() };
            let image =
                pumice_game::icons::item(&[l], &what, 128).ok_or_else(|| Error::not_found(format!("There is no picture of {}", p.item)))?;
            edit::icon(l, &image)?;
            draft::touch(ctx, &d.id)?;
            Ok(draft::info(ctx, draft::load(ctx, &d.id)?))
        })
        .await
    });
    r.add("studio.animate", Scope::ContentWrite, "Change the speed of an animated texture.", |ctx, p: AnimateParams| async move {
        change(ctx, p.id, p.path, move |l, path| edit::animate(l, path, &p.animation)).await
    });
    r.add("studio.reset", Scope::ContentWrite, "Put files back to how the game has them.", |ctx, p: ResetParams| async move {
        fsx::blocking(move || {
            draft::load(&ctx, &p.id)?;
            let token = edit::reset(&ctx, &p.id, &p.paths)?;
            draft::touch(&ctx, &p.id)?;
            Ok(ResetResult { token })
        })
        .await
    });
    r.add("studio.restore", Scope::ContentWrite, "Undo `studio.reset`.", |ctx, p: RestoreParams| async move {
        fsx::blocking(move || {
            edit::restore(&ctx, &p.id, &p.token)?;
            draft::touch(&ctx, &p.id)?;
            Ok(Ok_::Yes)
        })
        .await
    });
    r.add(
        "studio.openOutside",
        Scope::System,
        "Open a texture in the program this computer uses for pictures.",
        |ctx, p: PathParams| async move {
            with(ctx, p.id, move |ctx, d, l| {
                fsx::open_path(&edit::lend(ctx, l, &d.id, &p.path)?)?;
                Ok(Ok_::Yes)
            })
            .await
        },
    );
    r.add(
        "studio.takeBack",
        Scope::ContentWrite,
        "Take over what another program saved. True when something changed.",
        |ctx, p: PathParams| async move {
            with(ctx, p.id, move |ctx, d, l| {
                let new = edit::take_back(ctx, l, &d.id, &p.path)?;
                if new {
                    draft::touch(ctx, &d.id)?;
                }
                Ok(new)
            })
            .await
        },
    );
    r.add(
        "studio.texts",
        Scope::ContentRead,
        "Texts of the game in one language, with the changes of the pack.",
        |ctx, p: TextsParams| async move { with(ctx, p.id.clone(), move |_, _, l| words::texts(l, &p)).await as Result<Texts> },
    );
    r.add(
        "studio.setText",
        Scope::ContentWrite,
        "Change one text of the game, or take the original again.",
        |ctx, p: TextParams| async move {
            with(ctx, p.id, move |ctx, d, l| {
                words::set_text(l, &p.language, &p.key, p.text.as_deref())?;
                draft::touch(ctx, &d.id)?;
                Ok(Ok_::Yes)
            })
            .await
        },
    );
    r.add("studio.sounds", Scope::ContentRead, "Sounds of the game and those the pack replaces.", |ctx, p: IdParams| async move {
        with(ctx, p.id, |_, _, l| Ok::<Sounds, Error>(words::sounds(l))).await
    });
    r.add("studio.export", Scope::System, "Save a texture pack as a .zip file.", |ctx, p: ExportParams| async move {
        export::to_file(ctx, p.id, p.path).await
    })
    .yields::<export::Built>();
    r.add(
        "studio.install",
        Scope::ContentWrite,
        "Put a texture pack into an instance and select it.",
        |ctx, p: InstallParams| async move { export::install(ctx, p.id, p.instance, p.enable).await },
    )
    .yields::<export::Built>();
}
