//! The `skins.*` methods, and the skins that accounts wear.

use crate::accounts::pick;
use crate::builtin;
use crate::catalogue;
use crate::chain::{self, MINECRAFT, Profile, texture_id, valid_texture_id};
use crate::http::{self, Reply};
use crate::options::Options;
use crate::pack::{self, Wearer};
use crate::person;
use crate::pixels::{self, Layers};
use crate::records::{AccountKind, Cape, Record, SkinVariant, WornSkin};
use crate::session::{self, apply_profile, changed};
use crate::state::state;
use crate::wardrobe::{self, Draft, WardrobeSkin};
use crate::wiring::Wiring;
use base64::Engine;
use base64::prelude::BASE64_STANDARD as STANDARD;
use image::RgbaImage;
use pumice_base::hooks::before_change;
use pumice_base::prelude::*;
use pumice_base::reqwest::multipart::{Form, Part};
use pumice_base::reqwest::{Method, RequestBuilder};
use std::time::Duration;

const TEXTURES: &str = "The Minecraft texture server";

// ---------------------------------------------------------------------------------------------
// Public pictures

/// A picture from Mojang's CDN. The id is the hash of the content, so a copy never goes stale.
pub async fn texture(ctx: &Ctx, id: &str, attempts: u32) -> Result<Vec<u8>> {
    if !valid_texture_id(id) {
        return Err(Error::invalid("That is not a Minecraft texture"));
    }
    let path = ctx.paths.cache().join("textures").join(id);
    let cached = path.clone();
    if let Ok(bytes) = fsx::blocking(move || Ok(std::fs::read(&cached)?)).await {
        return Ok(bytes);
    }
    let url = format!("{}/texture/{id}", ctx.ext::<Wiring>().endpoints.textures);
    let r = http::send(ctx.net.request(Method::GET, &url), TEXTURES, attempts).await?;
    if r.status == 404 {
        return Err(Error::not_found("This texture does not exist any more"));
    }
    if !r.ok() {
        return Err(r.failure(TEXTURES));
    }
    let bytes = r.into_body();
    // The copy is kept for good, so a page of a captive portal must not become one.
    if !bytes.starts_with(b"\x89PNG") {
        return Err(Error::external("The Minecraft texture server did not send a picture").key("error.accounts.badAnswer"));
    }
    fsx::blocking(move || {
        fsx::write_atomic(&path, &bytes)?;
        Ok(bytes)
    })
    .await
}

pub struct PublicSkin {
    pub name: String,
    pub texture: String,
    pub variant: SkinVariant,
}

/// The skin of any player, by UUID. `None` for players with a built-in skin.
pub async fn public_skin(ctx: &Ctx, uuid: &str) -> Result<Option<PublicSkin>> {
    #[derive(Deserialize)]
    struct Answer {
        name: String,
        #[serde(default)]
        properties: Vec<Property>,
    }
    #[derive(Deserialize)]
    struct Property {
        name: String,
        value: String,
    }
    let url = format!("{}/session/minecraft/profile/{}", ctx.ext::<Wiring>().endpoints.session, uuid.replace('-', ""));
    let a: Answer = ctx.net.get_json_cached(&url, Duration::from_secs(3600)).await?;
    let textures = a
        .properties
        .iter()
        .find(|p| p.name == "textures")
        .and_then(|p| base64::engine::general_purpose::STANDARD.decode(&p.value).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or_default();
    let skin = &textures["textures"]["SKIN"];
    Ok(skin["url"].as_str().and_then(texture_id).map(|texture| PublicSkin {
        name: a.name,
        texture,
        variant: SkinVariant::from_api(skin["metadata"]["model"].as_str().unwrap_or_default()),
    }))
}

pub async fn player_uuid(ctx: &Ctx, name: &str) -> Result<String> {
    let name = name.trim();
    // Some very old accounts have names shorter than three characters.
    if name.is_empty() || name.len() > 25 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(Error::invalid(format!("\"{name}\" is not a valid player name")).key("error.accounts.badName"));
    }
    #[derive(Deserialize)]
    struct Answer {
        id: String,
    }
    let url = format!("{}/minecraft/profile/lookup/name/{name}", ctx.ext::<Wiring>().endpoints.minecraft);
    let r = http::send(ctx.net.request(Method::GET, &url), MINECRAFT, 3).await?;
    match r.status {
        // An empty answer is how some of their servers say "nobody".
        204 | 404 => Err(Error::not_found(format!("There is no player called {name}")).key("error.skins.noPlayer")),
        200..=299 => Ok(r.parse::<Answer>(MINECRAFT)?.id),
        _ => Err(r.failure(MINECRAFT)),
    }
}

/// The skin to draw for an account or a player. Never fails for a valid UUID: what cannot be
/// known is replaced by the skin the game gives to that player.
pub async fn look_of(ctx: &Ctx, who: &str) -> Result<(RgbaImage, SkinVariant)> {
    let record = state(ctx).records.get()?.find(who).ok().cloned();
    let uuid = uuid::Uuid::try_parse(record.as_ref().map_or(who, |r| &r.id))
        .map_err(|_| Error::not_found("There is no such account or player"))?;
    if let Some(r) = record {
        let Some(worn) = r.skin else { return Ok(built_in(ctx, uuid).await) };
        if let Some(sha1) = worn.sha1.clone() {
            let c = ctx.clone();
            if let Ok(image) = fsx::blocking(move || wardrobe::image(&c, &sha1)).await {
                return Ok((image, worn.variant));
            }
        }
        // Not in the wardrobe, or deleted from it.
        return Ok(match texture(ctx, &worn.texture, 1).await.and_then(|b| pixels::decode(&b)) {
            Ok(image) => (image, worn.variant),
            Err(_) => built_in(ctx, uuid).await,
        });
    }
    // Name-based UUIDs belong to offline players, whom Mojang does not know.
    if uuid.get_version_num() == 3 {
        return Ok(built_in(ctx, uuid).await);
    }
    let st = state(ctx);
    let key = uuid.to_string();
    if st.unknown_players.lock().get(&key).is_some_and(|until| *until > std::time::Instant::now()) {
        return Ok(built_in(ctx, uuid).await);
    }
    let found = tokio::time::timeout(Duration::from_secs(8), async {
        let s = public_skin(ctx, &key).await.ok()??;
        let image = pixels::decode(&texture(ctx, &s.texture, 1).await.ok()?).ok()?;
        Some((image, s.variant))
    })
    .await
    .ok()
    .flatten();
    if let Some(found) = found {
        return Ok(found);
    }
    {
        let mut unknown = st.unknown_players.lock();
        if unknown.len() > 2000 {
            unknown.clear();
        }
        unknown.insert(key, std::time::Instant::now() + Duration::from_secs(300));
    }
    Ok(built_in(ctx, uuid).await)
}

/// The skin the game gives to this player when there is no other.
async fn built_in(ctx: &Ctx, uuid: uuid::Uuid) -> (RgbaImage, SkinVariant) {
    let c = ctx.clone();
    match fsx::blocking(move || Ok(builtin::look(&c, uuid))).await {
        Ok(look) => look,
        Err(_) => (person::draw(uuid, SkinVariant::Classic), SkinVariant::Classic),
    }
}

// ---------------------------------------------------------------------------------------------
// Skins of accounts

/// Put the current skin of a Microsoft account into the wardrobe.
async fn adopt(ctx: &Ctx, id: &str) -> Result<()> {
    let r = state(ctx).records.get()?.find(id)?.clone();
    let Some(worn) = r.skin.filter(|s| s.sha1.is_none() && !s.texture.is_empty()) else { return Ok(()) };
    let bytes = texture(ctx, &worn.texture, 3).await?;
    let (c, id) = (ctx.clone(), id.to_owned());
    fsx::blocking(move || {
        let skin = wardrobe::add(&c, &pixels::decode(&bytes)?, Draft::named(r.name, Some(worn.variant)))?;
        state(&c).records.update(|f| {
            // The account may have changed clothes in the meantime.
            if let Some(s) = f.get_mut(&id)?.skin.as_mut().filter(|s| s.texture == worn.texture) {
                s.sha1 = Some(skin.sha1);
            }
            Ok(())
        })
    })
    .await?;
    changed(ctx);
    Ok(())
}

/// A missing picture is never a reason to fail a sign-in.
pub async fn adopt_quietly(ctx: &Ctx, id: &str) {
    if let Err(e) = adopt(ctx, id).await {
        tracing::info!("the current skin could not be fetched: {e}");
    }
}

/// Send a request as the player, renewing the token once if the services do not like it.
async fn as_player(ctx: &Ctx, id: &str, task: &TaskCtx, build: impl Fn(&str) -> Result<RequestBuilder>) -> Result<Reply> {
    let t = session::valid_token(ctx, id, task).await?;
    let r = http::send(build(t.access.expose())?, MINECRAFT, 2).await?;
    if r.status != 401 {
        return Ok(r);
    }
    let t = session::renew(ctx, id, task).await?;
    http::send(build(t.access.expose())?, MINECRAFT, 2).await
}

/// Skin and cape calls answer with the profile. Ask for it when they do not.
async fn take_profile(ctx: &Ctx, id: &str, r: &Reply, task: &TaskCtx) -> Result<Profile> {
    if let Ok(p) = Profile::parse(r) {
        return Ok(p);
    }
    let t = session::valid_token(ctx, id, task).await?;
    chain::profile(ctx, &t.access).await?.ok_or_else(|| Error::auth("This account has no Minecraft player name any more"))
}

/// Store the profile. `sha1` names the picture that was just uploaded.
async fn store_profile(ctx: &Ctx, id: &str, profile: Profile, sha1: Option<&str>) -> Result<()> {
    state(ctx).records.update(|f| {
        let r = f.get_mut(id)?;
        apply_profile(r, profile);
        if let (Some(sha1), Some(s)) = (sha1, r.skin.as_mut()) {
            s.sha1 = Some(sha1.to_owned());
        }
        Ok(())
    })?;
    changed(ctx);
    Ok(())
}

/// Bring the packs of these instances in line with the accounts. The skin of `first` wins when
/// two accounts get the same built-in skin.
async fn sync_packs(ctx: &Ctx, instances: &[String], first: &str) -> Vec<InstanceSkin> {
    let mut out = Vec::new();
    for id in instances {
        before_change(ctx, id, text!("accounts.reason.skinPack", "Changing the offline skin")).await;
        let (c, i, first) = (ctx.clone(), id.clone(), first.to_owned());
        let r = fsx::blocking(move || {
            let inst = c.instances.get(&i)?;
            let file = state(&c).records.get()?;
            let mut wearers: Vec<_> = file.accounts.iter().filter(|r| r.skin_instances.contains(&i)).collect();
            wearers.sort_by_key(|r| r.id != first);
            let mut ready = Vec::new();
            for r in wearers {
                let Some(WornSkin { sha1: Some(sha1), variant, .. }) = &r.skin else { continue };
                let uuid = uuid::Uuid::try_parse(&r.id).map_err(|_| Error::corrupt("An account has an invalid id"))?;
                ready.push(Wearer { uuid, skin: wardrobe::image(&c, sha1)?, variant: *variant });
            }
            pack::sync(&c, &inst, &ready)
        })
        .await;
        if r.is_ok() {
            ctx.events.emit(Event::ContentChanged { instance: id.clone() });
        }
        out.push(InstanceSkin { instance: id.clone(), ok: r.is_ok(), error: r.err() });
    }
    out
}

/// Take the offline skin of an account out of every instance, before the account goes away.
pub async fn forget_offline_skin(ctx: &Ctx, id: &str) {
    if let Err(e) = undress(ctx, id, None).await {
        tracing::warn!("the offline skin could not be removed: {e}");
    }
}

async fn undress(ctx: &Ctx, id: &str, only: Option<&[String]>) -> Result<Vec<InstanceSkin>> {
    let gone = state(ctx).records.update(|f| {
        let r = f.get_mut(id)?;
        let leaves = |i: &String| only.is_none_or(|o| o.contains(i));
        let gone: Vec<_> = r.skin_instances.iter().filter(|i| leaves(i)).cloned().collect();
        r.skin_instances.retain(|i| !leaves(i));
        if r.skin_instances.is_empty() {
            r.skin = None;
        }
        Ok(gone)
    })?;
    let present: Vec<_> = gone.into_iter().filter(|i| ctx.instances.get(i).is_ok()).collect();
    let out = sync_packs(ctx, &present, "").await;
    changed(ctx);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Types of the methods

/// What an account looks like now.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CurrentSkin {
    pub account: String,
    /// Wardrobe id. Empty when the account wears a built-in skin or it could not be fetched.
    pub skin: Option<String>,
    pub variant: SkinVariant,
    /// Id of the visible cape.
    pub cape: Option<String>,
    pub capes: Vec<Cape>,
    /// Instances that show the skin, for offline accounts.
    pub instances: Vec<String>,
    /// Who can see this skin. Show it next to the skin.
    pub visibility: Text,
}

async fn current(ctx: &Ctx, r: &Record) -> CurrentSkin {
    let variant = match (&r.skin, uuid::Uuid::try_parse(&r.id)) {
        (Some(s), _) => s.variant,
        (None, Ok(uuid)) => built_in(ctx, uuid).await.1,
        (None, Err(_)) => SkinVariant::default(),
    };
    CurrentSkin {
        account: r.id.clone(),
        skin: r.skin.as_ref().and_then(|s| s.sha1.clone()),
        variant,
        cape: r.capes.iter().find(|c| c.active).map(|c| c.id.clone()),
        capes: r.capes.clone(),
        instances: r.skin_instances.clone(),
        visibility: match r.kind {
            AccountKind::Microsoft => text!("skins.visibility.everyone", "Everyone who plays with you sees this skin."),
            AccountKind::Offline => text!(
                "skins.visibility.local",
                "Only you see this skin, only on this computer, and only in the chosen instances. It is a resource pack that replaces the built-in skin the game picks for this name."
            ),
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSkin {
    pub instance: String,
    pub ok: bool,
    pub error: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkinChange {
    pub current: CurrentSkin,
    /// One entry per changed instance, for offline accounts.
    pub instances: Vec<InstanceSkin>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AddParams {
    /// Path of a PNG file on this computer.
    #[serde(default)]
    path: Option<PathBuf>,
    /// An address on textures.minecraft.net.
    #[serde(default)]
    url: Option<String>,
    /// Copy the current skin of this player.
    #[serde(default)]
    player: Option<String>,
    /// A PNG picture in Base64.
    #[serde(default)]
    data: Option<String>,
    /// Id of a skin found with `skins.catalogue`.
    #[serde(default)]
    catalogue: Option<String>,
    #[serde(default)]
    name: Option<String>,
    /// Detected from the picture when omitted.
    #[serde(default)]
    variant: Option<SkinVariant>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SkinDeleteParams {
    /// Wardrobe id (sha1).
    skin: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ExportParams {
    /// Wardrobe id (sha1).
    skin: String,
    /// Where to write the PNG file.
    path: PathBuf,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct UpdateParams {
    /// Wardrobe id (sha1).
    skin: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    variant: Option<SkinVariant>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    favourite: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct CurrentParams {
    /// Account id, UUID or name. The active account when omitted.
    #[serde(default)]
    account: Option<String>,
    /// Ask the Minecraft services instead of using what is known.
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ApplyParams {
    /// Account id, UUID or name. The active account when omitted.
    #[serde(default)]
    account: Option<String>,
    /// Wardrobe id (sha1).
    skin: String,
    /// Arm width. The one saved with the skin when omitted.
    #[serde(default)]
    variant: Option<SkinVariant>,
    /// Offline accounts only: instances that should show the skin. Instances chosen before are
    /// updated as well.
    #[serde(default)]
    instances: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ResetParams {
    /// Account id, UUID or name. The active account when omitted.
    #[serde(default)]
    account: Option<String>,
    /// Offline accounts only: remove the skin from these instances. All of them when omitted.
    #[serde(default)]
    instances: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SetCapeParams {
    /// Account id, UUID or name. The active account when omitted.
    #[serde(default)]
    account: Option<String>,
    /// Id of an owned cape, or null to wear none.
    #[serde(default)]
    cape: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct LayersParams {
    /// Wardrobe id (sha1). Parts removed earlier can come back: the complete skin is remembered.
    skin: String,
    /// Parts to keep. Omitted parts are kept.
    layers: Layers,
    /// Name of the new skin.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct GameLayersParams {
    /// Instance ids or names.
    instances: Vec<String>,
}

/// Parts of the own player that the game draws. The other players see the same choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct GameLayers {
    pub cape: Option<bool>,
    pub hat: Option<bool>,
    pub jacket: Option<bool>,
    pub left_sleeve: Option<bool>,
    pub right_sleeve: Option<bool>,
    pub left_pants: Option<bool>,
    pub right_pants: Option<bool>,
}

impl GameLayers {
    fn slots(&mut self) -> [(&'static str, &mut Option<bool>); 7] {
        [
            ("modelPart_cape", &mut self.cape),
            ("modelPart_hat", &mut self.hat),
            ("modelPart_jacket", &mut self.jacket),
            ("modelPart_left_sleeve", &mut self.left_sleeve),
            ("modelPart_right_sleeve", &mut self.right_sleeve),
            ("modelPart_left_pants_leg", &mut self.left_pants),
            ("modelPart_right_pants_leg", &mut self.right_pants),
        ]
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SetGameLayersParams {
    /// Instance ids or names.
    instances: Vec<String>,
    /// Only the parts that are given change.
    layers: GameLayers,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstanceLayers {
    pub instance: String,
    /// False before Minecraft 1.8, which has no such options.
    pub supported: bool,
    /// Every part is visible until the options say otherwise.
    pub layers: GameLayers,
}

// ---------------------------------------------------------------------------------------------
// Implementations

async fn add(ctx: Ctx, p: AddParams) -> Result<WardrobeSkin> {
    let (bytes, name, variant) = match (&p.path, &p.url, &p.player, &p.data, &p.catalogue) {
        (Some(path), None, None, None, None) => {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let path = path.clone();
            let bytes = fsx::blocking(move || {
                let len = std::fs::metadata(&path).with_ctx(|| format!("Opening {}", path.display()))?.len();
                if len > pixels::MAX_FILE {
                    return Err(Error::invalid("This file is far too big to be a skin").key("error.skins.size"));
                }
                std::fs::read(&path).with_ctx(|| format!("Reading {}", path.display()))
            })
            .await?;
            (bytes, name, None)
        }
        (None, Some(url), None, None, None) => {
            let id = texture_id(url.trim()).ok_or_else(|| {
                Error::invalid("Only addresses on textures.minecraft.net can be used")
                    .key("error.skins.badUrl")
                    .hint("Download the picture from other sites and add the file.")
            })?;
            (texture(&ctx, &id, 3).await?, String::new(), None)
        }
        (None, None, Some(player), None, None) => {
            let uuid = player_uuid(&ctx, player).await?;
            let s = public_skin(&ctx, &uuid)
                .await?
                .ok_or_else(|| Error::not_found(format!("{player} wears one of the built-in skins")).key("error.skins.builtIn"))?;
            (texture(&ctx, &s.texture, 3).await?, s.name, Some(s.variant))
        }
        (None, None, None, Some(data), None) => {
            if data.len() as u64 > pixels::MAX_FILE * 4 / 3 + 4 {
                return Err(Error::invalid("This picture is far too big to be a skin").key("error.skins.size"));
            }
            let bytes = STANDARD.decode(data).map_err(|_| Error::invalid("The picture is not valid Base64"))?;
            (bytes, String::new(), None)
        }
        (None, None, None, None, Some(id)) => (catalogue::picture(&ctx, id).await?, String::new(), None),
        _ => return Err(Error::invalid("Give exactly one of `path`, `url`, `player`, `data` or `catalogue`")),
    };
    let name = p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&name).to_owned();
    let draft = Draft {
        name: if name.is_empty() { "Skin".into() } else { name },
        variant: p.variant.or(variant),
        tags: clean_tags(p.tags),
        original: None,
    };
    fsx::blocking(move || wardrobe::add(&ctx, &pixels::decode(&bytes)?, draft)).await
}

fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.trim();
        if !t.is_empty() && !out.iter().any(|o| o == t) {
            out.push(t.to_owned());
        }
    }
    out
}

fn update(ctx: &Ctx, p: UpdateParams) -> Result<WardrobeSkin> {
    let name = p.name.as_deref().map(str::trim);
    if name == Some("") {
        return Err(Error::invalid("The skin needs a name"));
    }
    wardrobe::change(ctx, &p.skin, |s| {
        if let Some(n) = name {
            s.name = n.to_owned();
        }
        if let Some(v) = p.variant {
            s.variant = v;
        }
        if let Some(t) = p.tags {
            s.tags = clean_tags(t);
        }
        if let Some(f) = p.favourite {
            s.favourite = f;
        }
    })?;
    wardrobe::get(ctx, &p.skin)
}

/// The record after an optional trip to the services.
async fn looked_up(ctx: &Ctx, p: &CurrentParams) -> Result<Record> {
    let r = pick(ctx, p.account.as_deref())?;
    if r.kind == AccountKind::Offline {
        return Ok(r);
    }
    if p.refresh {
        let t = session::valid_token(ctx, &r.id, &TaskCtx::silent()).await?;
        if let Some(profile) = chain::profile(ctx, &t.access).await? {
            store_profile(ctx, &r.id, profile, None).await?;
        }
    }
    adopt_quietly(ctx, &r.id).await;
    pick(ctx, Some(&r.id))
}

async fn apply(ctx: Ctx, p: ApplyParams) -> Result<TaskInfo> {
    let r = pick(&ctx, p.account.as_deref())?;
    let (c, sha1) = (ctx.clone(), p.skin.clone());
    let skin = fsx::blocking(move || wardrobe::get(&c, &sha1)).await?;
    let variant = p.variant.unwrap_or(skin.variant);
    let mut instances = Vec::new();
    if r.kind == AccountKind::Offline {
        for i in &p.instances {
            instances.push(ctx.instances.find(i)?.id.clone());
        }
        instances.extend(r.skin_instances.iter().filter(|i| ctx.instances.get(i).is_ok()).cloned());
        instances.sort();
        instances.dedup();
        if instances.is_empty() {
            return Err(Error::invalid("Choose the instances that should show the skin").key("error.skins.chooseInstances").hint(
                "Mojang does not store skins of offline accounts, so Pumice adds a small resource pack to the instances you choose.",
            ));
        }
    }
    let spec = TaskSpec::new("skins.apply", text!("task.skins.apply", "Changing the skin of {name}", name = r.name)).subject(r.id.clone());
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        let mut changes = Vec::new();
        if r.kind == AccountKind::Microsoft {
            let (c, sha1) = (ctx.clone(), skin.sha1.clone());
            let png = fsx::blocking(move || wardrobe::png(&c, &sha1)).await?;
            t.stage(text!("task.skins.apply.upload", "Sending it to Minecraft"));
            let url = format!("{}/minecraft/profile/skins", ctx.ext::<Wiring>().endpoints.minecraft);
            // Always the file, never the variant with an address: the CDN blocks that one.
            let reply = as_player(&ctx, &r.id, &t, |token| {
                let file = Part::bytes(png.clone()).file_name("skin.png").mime_str("image/png")?;
                let form = Form::new().text("variant", variant.as_str()).part("file", file);
                Ok(ctx.net.request(Method::POST, &url).bearer_auth(token).multipart(form))
            })
            .await?;
            if !reply.ok() {
                return Err(refused(&reply, "Minecraft did not accept the skin"));
            }
            let profile = take_profile(&ctx, &r.id, &reply, &t).await?;
            store_profile(&ctx, &r.id, profile, Some(&skin.sha1)).await?;
        } else {
            t.stage(text!("task.skins.apply.pack", "Writing the resource pack"));
            state(&ctx).records.update(|f| {
                let r = f.get_mut(&r.id)?;
                r.skin = Some(WornSkin { texture: String::new(), variant, sha1: Some(skin.sha1.clone()) });
                r.skin_instances = instances.clone();
                Ok(())
            })?;
            changes = sync_packs(&ctx, &instances, &r.id).await;
            // An instance that cannot show the skin must not be listed as one that does.
            let failed: Vec<_> = changes.iter().filter(|c| !c.ok).map(|c| c.instance.clone()).collect();
            state(&ctx).records.update(|f| {
                f.get_mut(&r.id)?.skin_instances.retain(|i| !failed.contains(i));
                Ok(())
            })?;
            changed(&ctx);
            if let Some(e) = changes.iter().find_map(|c| c.error.clone()).filter(|_| failed.len() == changes.len()) {
                return Err(e);
            }
        }
        let c = ctx.clone();
        fsx::blocking(move || wardrobe::change(&c, &skin.sha1, |s| s.last_used = Some(now_ms()))).await?;
        Ok(SkinChange { current: current(&ctx, &pick(&ctx, Some(&r.id))?).await, instances: changes })
    }))
}

fn refused(r: &Reply, message: &str) -> Error {
    match r.status {
        400 | 403 | 422 => Error::external(message)
            .key("error.skins.refused")
            .hint("Try again in a minute. If it keeps failing, change it once on minecraft.net to see their reason.")
            .details(json!({ "status": r.status })),
        _ => r.failure(MINECRAFT),
    }
}

async fn reset(ctx: Ctx, p: ResetParams) -> Result<TaskInfo> {
    let r = pick(&ctx, p.account.as_deref())?;
    let only = match &p.instances {
        Some(list) => Some(list.iter().map(|i| Ok(ctx.instances.find(i)?.id.clone())).collect::<Result<Vec<_>>>()?),
        None => None,
    };
    let spec = TaskSpec::new("skins.reset", text!("task.skins.reset", "Going back to the built-in skin of {name}", name = r.name))
        .subject(r.id.clone());
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        let mut changes = Vec::new();
        if r.kind == AccountKind::Microsoft {
            let url = format!("{}/minecraft/profile/skins/active", ctx.ext::<Wiring>().endpoints.minecraft);
            let reply = as_player(&ctx, &r.id, &t, |token| Ok(ctx.net.request(Method::DELETE, &url).bearer_auth(token))).await?;
            if !reply.ok() {
                return Err(refused(&reply, "Minecraft did not reset the skin"));
            }
            let profile = take_profile(&ctx, &r.id, &reply, &t).await?;
            store_profile(&ctx, &r.id, profile, None).await?;
            adopt_quietly(&ctx, &r.id).await;
        } else {
            changes = undress(&ctx, &r.id, only.as_deref()).await?;
        }
        Ok(SkinChange { current: current(&ctx, &pick(&ctx, Some(&r.id))?).await, instances: changes })
    }))
}

async fn set_cape(ctx: Ctx, p: SetCapeParams) -> Result<TaskInfo> {
    let r = pick(&ctx, p.account.as_deref())?;
    if r.kind == AccountKind::Offline {
        return Err(Error::unsupported("Offline accounts have no capes").key("error.skins.offlineCape"));
    }
    if let Some(cape) = &p.cape
        && !r.capes.iter().any(|c| c.id == *cape)
    {
        return Err(Error::not_found("This account does not own that cape").key("error.skins.unknownCape"));
    }
    let spec =
        TaskSpec::new("skins.setCape", text!("task.skins.setCape", "Changing the cape of {name}", name = r.name)).subject(r.id.clone());
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        let url = format!("{}/minecraft/profile/capes/active", ctx.ext::<Wiring>().endpoints.minecraft);
        let reply = as_player(&ctx, &r.id, &t, |token| {
            Ok(match &p.cape {
                Some(id) => ctx.net.request(Method::PUT, &url).bearer_auth(token).json(&json!({ "capeId": id })),
                None => ctx.net.request(Method::DELETE, &url).bearer_auth(token),
            })
        })
        .await?;
        if !reply.ok() {
            return Err(refused(&reply, "Minecraft did not change the cape"));
        }
        let profile = take_profile(&ctx, &r.id, &reply, &t).await?;
        store_profile(&ctx, &r.id, profile, None).await?;
        Ok(SkinChange { current: current(&ctx, &pick(&ctx, Some(&r.id))?).await, instances: vec![] })
    }))
}

fn layers(ctx: &Ctx, p: LayersParams) -> Result<WardrobeSkin> {
    let from = wardrobe::get(ctx, &p.skin)?;
    // Start from the complete skin, unless it was deleted.
    let root = from.original.as_deref().and_then(|o| wardrobe::image(ctx, o).ok().map(|i| (o.to_owned(), i)));
    let (original, image) = match root {
        Some(r) => r,
        None => (from.sha1.clone(), wardrobe::image(ctx, &from.sha1)?),
    };
    let name = p.name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or(from.name);
    let draft = Draft { name, variant: Some(from.variant), tags: from.tags, original: Some(original) };
    wardrobe::add(ctx, &pixels::with_layers(&image, p.layers), draft)
}

fn read_layers(ctx: &Ctx, instance: &str) -> Result<InstanceLayers> {
    let inst = ctx.instances.find(instance)?;
    let supported = has_model_parts(&inst.mc_version);
    let mut layers = GameLayers::default();
    if supported {
        let options = Options::read(&ctx.paths.game_dir(&inst.id).join("options.txt"))?;
        for (key, value) in layers.slots() {
            *value = Some(options.flag(key).unwrap_or(true));
        }
    }
    Ok(InstanceLayers { instance: inst.id.clone(), supported, layers })
}

fn has_model_parts(mc: &str) -> bool {
    // Snapshots are assumed to be recent. Alphas and betas (`a1.2.6`, `b1.7.3`) start with a letter.
    pack::release(mc).map_or(mc.starts_with(|c: char| c.is_ascii_digit()), |v| v >= (1, 8, 0))
}

async fn set_game_layers(ctx: Ctx, mut p: SetGameLayersParams) -> Result<Vec<InstanceLayers>> {
    // All of them have to exist before the first one changes.
    let found = p.instances.iter().map(|i| ctx.instances.find(i)).collect::<Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for inst in found {
        if has_model_parts(&inst.mc_version) {
            before_change(&ctx, &inst.id, text!("accounts.reason.layers", "Changing the visible skin layers")).await;
            let path = ctx.paths.game_dir(&inst.id).join("options.txt");
            let mut options = Options::read(&path)?;
            for (key, value) in p.layers.slots() {
                if let Some(v) = value {
                    options.set(key, if *v { "true" } else { "false" });
                }
            }
            options.write(&path)?;
        }
        out.push(read_layers(&ctx, &inst.id)?);
    }
    Ok(out)
}

pub fn register(r: &mut Registry) {
    r.add("skins.list", Scope::AccountsRead, "The local wardrobe, most recently used first.", |ctx: Ctx, _: NoParams| {
        fsx::blocking(move || wardrobe::list(&ctx))
    });
    r.add("skins.add", Scope::AccountsWrite, "Add a skin to the wardrobe from a PNG file or picture, a textures.minecraft.net address, a player name or an id of `skins.catalogue`. Old 64x32 skins are converted; HD skins are refused. A picture that is already there is returned as it is.", add);
    r.add(
        "skins.update",
        Scope::AccountsWrite,
        "Change the name, arm width, tags or favourite mark of a wardrobe skin.",
        |ctx: Ctx, p: UpdateParams| fsx::blocking(move || update(&ctx, p)),
    );
    r.add(
        "skins.export",
        Scope::AccountsWrite,
        "Save a wardrobe skin as a PNG file. Use `skins.layers` first to leave parts out.",
        |ctx: Ctx, p: ExportParams| {
            fsx::blocking(move || {
                if p.path.exists() && !p.overwrite {
                    return Err(Error::conflict(format!("{} already exists", p.path.display())).key("error.skins.fileExists"));
                }
                fsx::write_atomic(&p.path, &wardrobe::png(&ctx, &p.skin)?)?;
                Ok(Ok_::Yes)
            })
        },
    );
    r.add(
        "skins.delete",
        Scope::AccountsWrite,
        "Move a wardrobe skin to the system trash. Refused while one of the accounts wears it.",
        |ctx: Ctx, p: SkinDeleteParams| {
            fsx::blocking(move || {
                // Resource packs are rebuilt from the wardrobe, and the current skin always belongs in it.
                if !wardrobe::get(&ctx, &p.skin)?.worn_by.is_empty() {
                    return Err(Error::conflict("One of your accounts wears this skin")
                        .key("error.skins.inUse")
                        .hint("Choose another skin for that account first."));
                }
                wardrobe::delete(&ctx, &p.skin, p.permanent)?;
                Ok(Ok_::Yes)
            })
        },
    )
    .destructive();
    r.add(
        "skins.current",
        Scope::AccountsRead,
        "The skin and cape an account wears, and who can see them.",
        |ctx: Ctx, p: CurrentParams| async move { Ok(current(&ctx, &looked_up(&ctx, &p).await?).await) },
    );
    r.add("skins.capes", Scope::AccountsRead, "The capes an account owns.", |ctx: Ctx, p: CurrentParams| async move {
        Ok(looked_up(&ctx, &p).await?.capes)
    });
    r.add("skins.apply", Scope::AccountsWrite, "Wear a wardrobe skin. Microsoft accounts: uploaded, visible to everyone. Offline accounts: a resource pack in the chosen instances, visible only on this computer. The result of the task is a `SkinChange`.", apply);
    r.add("skins.reset", Scope::AccountsWrite, "Go back to the built-in skin. The result of the task is a `SkinChange`.", reset);
    r.add(
        "skins.setCape",
        Scope::AccountsWrite,
        "Wear one of the owned capes, or none. The result of the task is a `SkinChange`.",
        set_cape,
    );
    r.add(
        "skins.layers",
        Scope::AccountsWrite,
        "Make a new wardrobe skin with only some of the outer parts (hat, jacket, sleeves, pants). Apply it to use it.",
        |ctx: Ctx, p: LayersParams| fsx::blocking(move || layers(&ctx, p)),
    );
    r.add(
        "skins.gameLayers",
        Scope::InstancesRead,
        "Which outer parts and cape the game shows in these instances (options.txt).",
        |ctx: Ctx, p: GameLayersParams| fsx::blocking(move || p.instances.iter().map(|i| read_layers(&ctx, i)).collect::<Result<Vec<_>>>()),
    );
    r.add(
        "skins.setGameLayers",
        Scope::InstancesWrite,
        "Show or hide outer parts and the cape in these instances (options.txt). A running game overwrites it when it closes.",
        set_game_layers,
    );
}
