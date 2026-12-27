//! Microsoft token -> Xbox Live -> XSTS -> Minecraft -> ownership and profile.

use crate::http::{self, Reply};
use crate::records::{Cape, SkinVariant, WornSkin};
use crate::secret::Secret;
use crate::wiring::Wiring;
use base64::Engine;
use pumice_base::prelude::*;
use pumice_base::reqwest::Method;

const XBOX: &str = "Xbox Live";
pub const MINECRAFT: &str = "Minecraft services";

/// A Minecraft session. Never leaves this crate except through [`crate::for_launch`].
#[derive(Debug)]
pub struct Session {
    pub token: Secret<String>,
    pub expires_at: i64,
    /// Xbox user id, when the services reveal it. The game only uses it for telemetry.
    pub xuid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XboxToken {
    token: Secret<String>,
    display_claims: Claims,
}

#[derive(Deserialize)]
struct Claims {
    xui: Vec<Claim>,
}

#[derive(Deserialize)]
struct Claim {
    uhs: String,
    #[serde(default)]
    xid: String,
}

impl XboxToken {
    fn claim(&self) -> Result<&Claim> {
        self.display_claims
            .xui
            .first()
            .ok_or_else(|| Error::external("Xbox Live sent an answer Pumice does not understand").key("error.accounts.badAnswer"))
    }
}

/// Turn a Microsoft access token into a Minecraft session.
pub async fn session(ctx: &Ctx, microsoft: &Secret<String>, task: &TaskCtx) -> Result<Session> {
    let (user, hash, xuid) = match xbox(ctx, microsoft).await {
        Ok(x) => x,
        // Tokens that expired between two steps, or a mix-up on their side: worth one more try.
        Err(Step::Restart) => xbox(ctx, microsoft).await.map_err(Step::into_error)?,
        Err(Step::Failed(e)) => return Err(e),
    };
    task.check()?;
    let w = ctx.ext::<Wiring>();
    let url = format!("{}/authentication/login_with_xbox", w.endpoints.minecraft);
    let identity = Secret::new(format!("XBL3.0 x={hash};{}", user.expose()));
    let req = ctx.net.request(Method::POST, &url).json(&json!({ "identityToken": identity.expose() }));
    let r = http::send(req, MINECRAFT, 3).await?;
    if !r.ok() {
        return Err(minecraft_refusal(&r));
    }
    #[derive(Deserialize)]
    struct Login {
        access_token: Secret<String>,
        expires_in: i64,
    }
    let login: Login = r.parse(MINECRAFT)?;
    let xuid = if xuid.is_empty() { jwt_xuid(login.access_token.expose()).unwrap_or_default() } else { xuid };
    Ok(Session { expires_at: now_ms() + login.expires_in.max(0) * 1000, token: login.access_token, xuid })
}

enum Step {
    Restart,
    Failed(Error),
}

impl From<Error> for Step {
    fn from(e: Error) -> Self {
        Step::Failed(e)
    }
}

impl Step {
    fn into_error(self) -> Error {
        match self {
            Step::Failed(e) => e,
            Step::Restart => Error::external("Xbox Live did not accept the sign-in")
                .key("error.accounts.xboxRejected")
                .hint("Check that the date and time of this computer are right, then sign in again."),
        }
    }
}

/// Returns the XSTS token, the user hash and the Xbox user id.
async fn xbox(ctx: &Ctx, microsoft: &Secret<String>) -> Result<(Secret<String>, String, String), Step> {
    let w = ctx.ext::<Wiring>();
    let body = json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={}", microsoft.expose()),
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
    });
    let r = http::send(ctx.net.request(Method::POST, &w.endpoints.xbox).json(&body), XBOX, 3).await?;
    let user: XboxToken = match r.status {
        200..=299 => r.parse(XBOX)?,
        400 | 401 | 403 => return Err(Step::Restart),
        _ => return Err(r.failure(XBOX).into()),
    };

    let body = json!({
        "Properties": { "SandboxId": "RETAIL", "UserTokens": [user.token.expose()] },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT",
    });
    let r = http::send(ctx.net.request(Method::POST, &w.endpoints.xsts).json(&body), XBOX, 3).await?;
    if !r.ok() {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Refused {
            #[serde(rename = "XErr")]
            x_err: u64,
        }
        // The body is often empty, so the code may be missing.
        return Err(match r.json::<Refused>() {
            Some(Refused { x_err: 2148916262 }) => Step::Restart,
            Some(x) => Step::Failed(xerr(x.x_err)),
            None if matches!(r.status, 400 | 401 | 403) => Step::Restart,
            None => Step::Failed(r.failure(XBOX)),
        });
    }
    let xsts: XboxToken = r.parse(XBOX)?;
    let claim = xsts.claim()?;
    if claim.uhs != user.claim()?.uhs {
        return Err(Step::Restart);
    }
    let (hash, xuid) = (claim.uhs.clone(), claim.xid.clone());
    Ok((xsts.token, hash, xuid))
}

/// Community-known refusals of XSTS. The number is always shown: Microsoft documents none of them.
pub fn xerr(code: u64) -> Error {
    let family = "https://account.microsoft.com/family/";
    // i18n-texts
    let (key, message, hint, url) = match code {
        2148916227 => (
            "error.accounts.xbox.banned",
            "This account is banned from Xbox, so it cannot sign in to Minecraft",
            "Check the status of the account on the Xbox enforcement page.",
            "https://enforcement.xbox.com",
        ),
        2148916229 => (
            "error.accounts.xbox.guardian",
            "A parent or guardian has not allowed this account to play online yet",
            "They can allow it in the Microsoft family settings.",
            family,
        ),
        2148916233 => (
            "error.accounts.xbox.noProfile",
            "This Microsoft account has no Xbox profile yet",
            "Create one for free, then sign in again. If you play with another Microsoft account, choose that one.",
            "https://signup.live.com/signup",
        ),
        2148916234 => (
            "error.accounts.xbox.terms",
            "The Xbox terms of use have not been accepted with this account",
            "Sign in once on xbox.com, accept them, then try again.",
            "https://www.xbox.com",
        ),
        2148916235 => (
            "error.accounts.xbox.region",
            "Xbox Live is not available in the country of this account",
            "The country is part of the Microsoft account settings.",
            "https://account.microsoft.com/profile",
        ),
        2148916236 => (
            "error.accounts.xbox.age",
            "Microsoft asks for a proof of age for this account",
            "Sign in on the Microsoft site and follow the steps, then try again.",
            "https://login.live.com/login.srf",
        ),
        2148916237 => (
            "error.accounts.xbox.playtime",
            "Xbox does not let this account play right now, most likely because of a screen time limit",
            "Check the limits in the Microsoft family settings.",
            family,
        ),
        2148916238 => (
            "error.accounts.xbox.child",
            "This account belongs to someone under 18 and must be part of a Microsoft family",
            "An adult has to add it to their family group first.",
            family,
        ),
        _ => (
            "error.accounts.xbox.unknown",
            "Xbox Live refused the sign-in",
            "Try again later, or sign in on xbox.com to see if the account needs attention.",
            "https://www.xbox.com",
        ),
    };
    Error::auth(format!("{message} (code {code})")).key(key).hint(hint).details(json!({ "xerr": code, "url": url }))
}

fn minecraft_refusal(r: &Reply) -> Error {
    let reason = r.json::<Value>().and_then(|v| v["details"]["reason"].as_str().map(str::to_owned));
    match r.status {
        403 if reason.as_deref() == Some("ACCOUNT_SUSPENDED") => {
            Error::auth("This account is suspended from Minecraft").key("error.accounts.suspended").hint("Mojang support can tell why.")
        }
        403 if r.mentions("app registration") || r.mentions("appreginfo") => {
            Error::auth("Mojang has not approved this build of Pumice yet, so Microsoft accounts cannot play with it")
                .key("error.accounts.notApproved")
                .hint("Your account is fine. Use an official build, or see docs/microsoft-login.md.")
                .details(json!({ "url": crate::msa::DOCS }))
        }
        401 | 403 => {
            Error::auth("Minecraft did not accept the sign-in").key("error.accounts.minecraftRejected").hint("Try again in a few minutes.")
        }
        _ => r.failure(MINECRAFT),
    }
}

/// The Minecraft token is a JWT that names the Xbox user. Best effort: nothing depends on it.
fn jwt_xuid(token: &str) -> Option<String> {
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
    let v: Value = serde_json::from_slice(&payload).ok()?;
    v["xuid"].as_str().filter(|s| s.bytes().all(|b| b.is_ascii_digit())).map(str::to_owned)
}

/// What the services say about a player. Every skin and cape call answers with it.
#[derive(Debug, Clone)]
pub struct Profile {
    /// With dashes.
    pub id: String,
    pub name: String,
    pub skin: Option<WornSkin>,
    pub capes: Vec<Cape>,
}

#[derive(Deserialize)]
struct RawProfile {
    id: String,
    name: String,
    #[serde(default)]
    skins: Vec<RawTexture>,
    #[serde(default)]
    capes: Vec<RawTexture>,
}

#[derive(Deserialize)]
struct RawTexture {
    #[serde(default)]
    id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    variant: String,
    #[serde(default)]
    alias: String,
}

impl Profile {
    pub fn parse(r: &Reply) -> Result<Self> {
        let raw: RawProfile = r.parse(MINECRAFT)?;
        let id = uuid::Uuid::try_parse(&raw.id)
            .map_err(|_| Error::external("Minecraft services sent an invalid player id").key("error.accounts.badAnswer"))?;
        let active = |t: &&RawTexture| t.state.eq_ignore_ascii_case("active");
        Ok(Self {
            id: id.hyphenated().to_string(),
            name: raw.name,
            skin: raw
                .skins
                .iter()
                .find(active)
                .and_then(|t| Some(WornSkin { texture: texture_id(&t.url)?, variant: SkinVariant::from_api(&t.variant), sha1: None })),
            capes: raw
                .capes
                .iter()
                .filter_map(|t| {
                    Some(Cape {
                        id: t.id.clone(),
                        name: t.alias.clone(),
                        active: t.state.eq_ignore_ascii_case("active"),
                        texture: texture_id(&t.url)?,
                    })
                })
                .collect(),
        })
    }
}

/// `http(s)://textures.minecraft.net/texture/<id>` -> `<id>`. Nothing else is accepted.
pub fn texture_id(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let id = rest.strip_prefix("textures.minecraft.net/texture/")?;
    valid_texture_id(id).then(|| id.to_owned())
}

pub fn valid_texture_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `Ok(None)` when the account has not chosen a player name.
pub async fn profile(ctx: &Ctx, token: &Secret<String>) -> Result<Option<Profile>> {
    let url = format!("{}/minecraft/profile", ctx.ext::<Wiring>().endpoints.minecraft);
    let r = http::send(ctx.net.request(Method::GET, &url).bearer_auth(token.expose()), MINECRAFT, 3).await?;
    match r.status {
        200..=299 => Profile::parse(&r).map(Some),
        404 => Ok(None),
        401 => Err(minecraft_refusal(&r)),
        _ => Err(r.failure(MINECRAFT)),
    }
}

/// The profile of an account that may play. A profile only exists for accounts that own the game
/// or opened it through Game Pass, so it settles the question even when the shop list is empty.
pub async fn owned_profile(ctx: &Ctx, token: &Secret<String>) -> Result<Profile> {
    let (profile, products) = tokio::join!(profile(ctx, token), products(ctx, token));
    if let Some(p) = profile? {
        return Ok(p);
    }
    let products = products?;
    let has = |names: &[&str]| products.iter().any(|p| names.contains(&p.as_str()));
    if has(&["product_minecraft", "game_minecraft"]) {
        return Err(Error::auth("This account owns Minecraft but has no player name yet")
            .key("error.accounts.noPlayerName")
            .hint("Choose one on minecraft.net, then sign in again.")
            .details(json!({ "url": "https://www.minecraft.net/msaprofile/mygames/editprofile" })));
    }
    if products.iter().any(|p| p.starts_with("product_game_pass")) {
        return Err(Error::auth("This account can play through Game Pass but has no player profile yet")
            .key("error.accounts.gamePassFirstRun")
            .hint("Open the official Minecraft Launcher once with this account and start Java Edition, then sign in again."));
    }
    Err(Error::auth("This Microsoft account does not own Minecraft: Java Edition")
        .key("error.accounts.notOwned")
        .hint("Did you use the right account? With Game Pass, open the official Minecraft Launcher once first.")
        .details(json!({ "url": "https://www.minecraft.net/store/minecraft-java-bedrock-edition-pc" })))
}

async fn products(ctx: &Ctx, token: &Secret<String>) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Store {
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        name: String,
    }
    let url = format!("{}/entitlements/mcstore", ctx.ext::<Wiring>().endpoints.minecraft);
    let r = http::send(ctx.net.request(Method::GET, &url).bearer_auth(token.expose()), MINECRAFT, 3).await?;
    if !r.ok() {
        return Err(r.failure(MINECRAFT));
    }
    Ok(r.parse::<Store>(MINECRAFT)?.items.into_iter().map(|i| i.name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_refusal_is_distinct_and_shows_its_code() {
        let codes = [2148916227, 2148916229, 2148916233, 2148916234, 2148916235, 2148916236, 2148916237, 2148916238, 1];
        let mut keys = std::collections::HashSet::new();
        for c in codes {
            let e = xerr(c);
            assert!(e.message.contains(&c.to_string()) && e.hint.is_some());
            assert_eq!(e.details.unwrap()["xerr"], c);
            assert!(keys.insert(e.key.unwrap()));
        }
    }

    #[test]
    fn texture_addresses() {
        let id = "a".repeat(64);
        assert_eq!(texture_id(&format!("http://textures.minecraft.net/texture/{id}")), Some(id.clone()));
        for bad in [
            format!("https://evil.example/texture/{id}"),
            format!("https://textures.minecraft.net.evil.example/texture/{id}"),
            "https://textures.minecraft.net/texture/../x".into(),
            format!("https://textures.minecraft.net/texture/{id}?x=1"),
        ] {
            assert_eq!(texture_id(&bad), None, "{bad}");
        }
    }

    #[test]
    fn xuid_from_token() {
        let enc = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        let t = format!("{}.{}.sig", enc("{}"), enc(r#"{"xuid":"2535400000000000"}"#));
        assert_eq!(jwt_xuid(&t).as_deref(), Some("2535400000000000"));
        assert_eq!(jwt_xuid("opaque"), None);
    }
}
