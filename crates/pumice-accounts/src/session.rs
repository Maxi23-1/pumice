//! Keeping Microsoft accounts signed in, and handing an account to the game.

use crate::chain::{self, Profile};
use crate::msa::{self, MsTokens, Refusal};
use crate::records::{AccountKind, Problem, ProblemKind, Record};
use crate::secret::Secret;
use crate::state::state;
use crate::{offline, skins};
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use std::fmt;
use std::time::Duration;

const MINUTE: i64 = 60_000;
/// Below this, the game does not start with the token it has.
pub const RENEW_BEFORE: i64 = 10 * MINUTE;
/// Below this, a renewal is attempted but not required: a running game cannot get a new token,
/// and joining servers stops working when the old one ends.
const RENEW_EARLY: i64 = 4 * 60 * MINUTE;
/// How long a start waits for a renewal it could do without.
const EARLY_PATIENCE: Duration = Duration::from_secs(5);

/// Everything the game needs to know about the player.
#[derive(Clone)]
pub struct LaunchAccount {
    pub id: String,
    pub name: String,
    /// With dashes. Every version of the game accepts it with and without them.
    pub uuid: String,
    /// `"0"` when `offline`.
    pub access_token: String,
    /// `msa` or `legacy`.
    pub user_type: String,
    /// Empty when unknown.
    pub xuid: String,
    /// Empty for offline accounts.
    pub client_id: String,
    /// No valid session: single player and offline-mode servers only.
    pub offline: bool,
}

/// The token stays out of logs even when someone prints the whole value.
impl fmt::Debug for LaunchAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LaunchAccount")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("user_type", &self.user_type)
            .field("offline", &self.offline)
            .field("access_token", &"[redacted]")
            .finish_non_exhaustive()
    }
}

/// One entry of the encrypted file.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    /// A refresh token only works with the application that obtained it.
    pub client_id: String,
    pub refresh: Option<Secret<String>>,
    pub access: Secret<String>,
    pub expires_at: i64,
    #[serde(default)]
    pub xuid: String,
}

impl Tokens {
    fn seal(&self) -> Secret<String> {
        json!({
            "clientId": self.client_id,
            "refresh": self.refresh.as_ref().map(Secret::expose),
            "access": self.access.expose(),
            "expiresAt": self.expires_at,
            "xuid": self.xuid,
        })
        .to_string()
        .into()
    }

    pub async fn load(ctx: &Ctx, id: &str) -> Result<Option<Self>> {
        let (vault, key) = (state(ctx).vault.clone(), vault_key(id));
        let raw = fsx::blocking(move || vault.get(&key)).await?;
        // The parser quotes what it dislikes, so its message is dropped.
        Ok(raw.and_then(|s| serde_json::from_str(s.expose()).ok()))
    }

    /// Returns true when the tokens will not survive a restart.
    async fn save(&self, ctx: &Ctx, id: &str) -> Result<bool> {
        let (vault, key, value) = (state(ctx).vault.clone(), vault_key(id), self.seal());
        fsx::blocking(move || {
            vault.put(&key, &value)?;
            Ok(vault.is_volatile())
        })
        .await
    }
}

fn vault_key(id: &str) -> String {
    format!("account:{id}")
}

pub async fn forget_tokens(ctx: &Ctx, id: &str) -> Result<()> {
    let (vault, key) = (state(ctx).vault.clone(), vault_key(id));
    fsx::blocking(move || vault.delete(&key)).await
}

pub fn changed(ctx: &Ctx) {
    ctx.events.emit(Event::AccountsChanged);
}

fn sign_in_again(reason: &Text) -> Error {
    Error::auth(reason.en.clone())
        .key("error.accounts.signInAgain")
        .hint("Sign in with Microsoft again to keep playing online.")
}

fn mark(ctx: &Ctx, id: &str, kind: ProblemKind, reason: Text) {
    let done = state(ctx).records.update(|f| {
        f.get_mut(id)?.problem = Some(Problem { kind, reason });
        Ok(())
    });
    match done {
        Ok(()) => changed(ctx),
        Err(e) => tracing::warn!("could not save the state of an account: {e}"),
    }
}

/// Take over what the services say about the player.
pub fn apply_profile(r: &mut Record, p: Profile) {
    r.name = p.name;
    r.capes = p.capes;
    let known = r.skin.take();
    r.skin = p.skin.map(|mut s| {
        if let Some(k) = known.filter(|k| k.texture == s.texture) {
            s.sha1 = k.sha1;
        }
        s
    });
}

/// Finish a sign-in: walk the chain, save the account, fetch its skin.
pub async fn sign_in(ctx: &Ctx, client_id: String, ms: MsTokens, set_active: bool, task: &TaskCtx) -> Result<String> {
    task.stage(text!("task.accounts.login.xbox", "Signing in to Xbox Live"));
    let s = chain::session(ctx, &ms.access_token, task).await?;
    task.check()?;
    task.stage(text!("task.accounts.login.ownership", "Checking that you own the game"));
    let profile = chain::owned_profile(ctx, &s.token).await?;
    task.check()?;
    let id = profile.id.clone();
    let tokens =
        Tokens { client_id, refresh: ms.refresh_token, access: s.token, expires_at: s.expires_at, xuid: s.xuid };
    let volatile = tokens.save(ctx, &id).await?;
    state(ctx).records.update(|f| {
        let now = now_ms();
        let mut r = f.accounts.iter().find(|r| r.id == id).cloned().unwrap_or_else(|| Record {
            id: id.clone(),
            kind: AccountKind::Microsoft,
            name: String::new(),
            added_at: now,
            last_used: None,
            token_expires_at: None,
            volatile,
            problem: None,
            skin: None,
            capes: vec![],
            skin_instances: vec![],
        });
        apply_profile(&mut r, profile);
        r.token_expires_at = Some(tokens.expires_at);
        r.volatile = volatile;
        r.problem = None;
        f.upsert(r);
        f.ownership_verified_at.get_or_insert(now);
        if set_active || f.active().is_none() {
            f.active = Some(id.clone());
        }
        Ok(())
    })?;
    changed(ctx);
    task.stage(text!("task.accounts.login.skin", "Fetching your skin"));
    skins::adopt_quietly(ctx, &id).await;
    Ok(id)
}

/// Get a new Minecraft token. Callers that arrive while one is running share its result.
pub async fn renew(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<Tokens> {
    let before = load_or_explain(ctx, id).await?.expires_at;
    let st = state(ctx);
    let lock = st.refresh_lock(id);
    let _one = lock.lock().await;
    let mut tokens = load_or_explain(ctx, id).await?;
    if tokens.expires_at != before {
        return Ok(tokens);
    }

    let expired = || {
        text!(
            "accounts.reason.signInExpired",
            "Microsoft ended this sign-in. That happens after a password change or a long time without playing."
        )
    };
    let fresh = match &tokens.refresh {
        Some(r) => msa::refresh(ctx, &tokens.client_id, r).await,
        None => Err(Refusal::NeedsSignIn),
    };
    let fresh = match fresh {
        Ok(t) => t,
        Err(Refusal::Failed(e)) => return Err(e),
        Err(_) => {
            mark(ctx, id, ProblemKind::SignIn, expired());
            return Err(sign_in_again(&expired()));
        }
    };
    if let Some(r) = fresh.refresh_token {
        // Saved before it is used: a crash during the next steps must not lose the new one.
        tokens.refresh = Some(r);
        if let Err(e) = tokens.save(ctx, id).await {
            tracing::warn!("the renewed sign-in could not be saved: {e}");
        }
    }
    let s = match chain::session(ctx, &fresh.access_token, task).await {
        Ok(s) => s,
        Err(e) => {
            if e.code == ErrorCode::AuthRequired {
                let reason =
                    Text { key: e.key.clone().unwrap_or_default(), en: e.message.clone(), args: Default::default() };
                mark(ctx, id, ProblemKind::Attention, reason);
            }
            return Err(e);
        }
    };
    (tokens.access, tokens.expires_at) = (s.token, s.expires_at);
    if !s.xuid.is_empty() {
        tokens.xuid = s.xuid;
    }
    // A name or skin change is nice to know, but not worth failing over.
    let profile = chain::profile(ctx, &tokens.access).await;
    let volatile = tokens.save(ctx, id).await.unwrap_or_else(|e| {
        tracing::warn!("the renewed sign-in could not be saved: {e}");
        true
    });
    let saved = st.records.update(|f| {
        let r = f.get_mut(id)?;
        r.token_expires_at = Some(tokens.expires_at);
        r.volatile = volatile;
        r.problem = None;
        match profile {
            Ok(Some(p)) => apply_profile(r, p),
            Ok(None) => {
                r.problem = Some(Problem {
                    kind: ProblemKind::Attention,
                    reason: text!(
                        "accounts.reason.noPlayer",
                        "This account has no Minecraft player name any more. Check it on minecraft.net."
                    ),
                });
            }
            Err(e) => tracing::info!("the profile could not be updated: {e}"),
        }
        Ok(())
    });
    if let Err(e) = saved {
        if e.code == ErrorCode::NotFound {
            // Removed while we were busy: do not leave its tokens behind.
            forget_tokens(ctx, id).await?;
        }
        return Err(e);
    }
    changed(ctx);
    Ok(tokens)
}

async fn load_or_explain(ctx: &Ctx, id: &str) -> Result<Tokens> {
    if let Some(t) = Tokens::load(ctx, id).await? {
        return Ok(t);
    }
    let st = state(ctx);
    let kept_in_memory = st.records.get()?.find(id)?.volatile;
    if st.vault.is_volatile() && !kept_in_memory {
        // Nothing is wrong with the account, so its state is not touched.
        return Err(Error::auth("The keychain of this computer is locked, so the saved sign-in cannot be read")
            .key("error.accounts.keychainLocked")
            .hint("Unlock it and try again."));
    }
    let reason = if kept_in_memory { reason_volatile() } else { reason_unreadable() };
    mark(ctx, id, ProblemKind::SignIn, reason.clone());
    Err(sign_in_again(&reason))
}

pub fn reason_volatile() -> Text {
    text!("accounts.reason.notSaved", "This system has no keychain, so the sign-in only lasted until Pumice closed.")
}

fn reason_unreadable() -> Text {
    text!("accounts.reason.unreadable", "The saved sign-in cannot be read on this computer.")
}

/// A token good for at least [`RENEW_BEFORE`].
pub async fn valid_token(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<Tokens> {
    let t = load_or_explain(ctx, id).await?;
    if t.expires_at - now_ms() >= RENEW_BEFORE { Ok(t) } else { renew(ctx, id, task).await }
}

/// The account to start the game with: `account` when given, the active one otherwise.
///
/// Renews the token when needed. Without a network, a Microsoft account still starts the game with
/// its real name and UUID, in offline mode.
pub async fn for_launch(ctx: &Ctx, account: Option<&str>) -> Result<LaunchAccount> {
    let st = state(ctx);
    let file = st.records.get()?;
    let r = match account {
        Some(a) => file.find(a)?,
        None => file.active().ok_or_else(|| {
            Error::auth("There is no account to play with yet")
                .key("error.accounts.none")
                .hint("Sign in with Microsoft or add an offline account.")
        })?,
    }
    .clone();
    let out = match r.kind {
        AccountKind::Offline => {
            offline::check_allowed(ctx, &file)?;
            without_session(&r, "legacy")
        }
        AccountKind::Microsoft => microsoft(ctx, r).await?,
    };
    st.records.update(|f| {
        if let Ok(r) = f.get_mut(&out.id) {
            r.last_used = Some(now_ms());
        }
        Ok(())
    })?;
    changed(ctx);
    Ok(out)
}

fn without_session(r: &Record, user_type: &str) -> LaunchAccount {
    LaunchAccount {
        id: r.id.clone(),
        name: r.name.clone(),
        uuid: r.id.clone(),
        access_token: "0".into(),
        user_type: user_type.into(),
        xuid: String::new(),
        client_id: String::new(),
        offline: true,
    }
}

async fn microsoft(ctx: &Ctx, r: Record) -> Result<LaunchAccount> {
    let tokens = load_or_explain(ctx, &r.id).await?;
    let left = tokens.expires_at - now_ms();
    let tokens = if left >= RENEW_EARLY {
        tokens
    } else if left >= RENEW_BEFORE {
        // Runs on its own so that a slow answer is still saved after the game has started.
        let (c, id) = (ctx.clone(), r.id.clone());
        let job = tokio::spawn(async move { renew(&c, &id, &TaskCtx::silent()).await });
        match tokio::time::timeout(EARLY_PATIENCE, job).await {
            Ok(Ok(Ok(fresh))) => fresh,
            _ => tokens,
        }
    } else {
        match renew(ctx, &r.id, &TaskCtx::silent()).await {
            Ok(fresh) => fresh,
            Err(e) if e.code == ErrorCode::Network && left > MINUTE => tokens,
            Err(e) if e.code == ErrorCode::Network => {
                tracing::info!("starting in offline mode: {e}");
                ctx.events.emit(Event::Notice {
                    level: LogLevel::Warn,
                    title: text!("accounts.notice.offline", "Playing offline as {name}", name = r.name),
                    body: Some(text!(
                        "accounts.notice.offlineBody",
                        "The sign-in could not be renewed without a connection. Single player works; online servers will not let you in."
                    )),
                    action: None,
                });
                return Ok(without_session(&r, "msa"));
            }
            Err(e) => return Err(e),
        }
    };
    // The renewal may have brought a new name.
    let name = state(ctx).records.get()?.find(&r.id).map_or(r.name, |r| r.name.clone());
    Ok(LaunchAccount {
        uuid: r.id.clone(),
        id: r.id,
        name,
        access_token: tokens.access.into_inner(),
        user_type: "msa".into(),
        xuid: tokens.xuid,
        client_id: tokens.client_id,
        offline: false,
    })
}
