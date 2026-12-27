//! The `accounts.*` methods.

use crate::loopback::Loopback;
use crate::msa::{self, Challenge, ClientIdSource, DOCS};
use crate::offline;
use crate::records::{AccountKind, AccountsFile, Cape, ProblemKind, Record, SkinVariant};
use crate::session::{self, RENEW_BEFORE, changed};
use crate::skins;
use crate::state::{State, state};
use crate::vault::StorageStatus;
use crate::wiring::Wiring;
use pumice_base::prelude::*;
use pumice_base::tasks::TaskState;
use std::time::Duration;

const LOGIN: &str = "accounts.login";
/// How long the browser may take to come back.
const BROWSER_PATIENCE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AccountStatus {
    Ok,
    /// The game token is about to end. It is renewed on its own the next time the game starts.
    Expiring,
    /// Only a new sign-in brings it back.
    Expired,
    /// An offline account, ready to use.
    Offline,
    NeedsAttention,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub name: String,
    /// With dashes.
    pub uuid: String,
    pub kind: AccountKind,
    pub status: AccountStatus,
    /// Why the status is not simply good.
    pub reason: Option<Text>,
    /// Used when nothing else is chosen.
    pub active: bool,
    pub added_at: i64,
    pub last_used: Option<i64>,
    /// Wardrobe id (sha1) of the current skin, when known.
    pub skin: Option<String>,
    pub skin_variant: Option<SkinVariant>,
    pub capes: Vec<Cape>,
}

fn info(st: &State, file: &AccountsFile, r: &Record, offline_ok: &Result<()>) -> AccountInfo {
    let (status, reason) = match (r.kind, &r.problem) {
        (AccountKind::Offline, _) => match offline_ok {
            Ok(()) => (AccountStatus::Offline, None),
            Err(e) => (
                AccountStatus::NeedsAttention,
                Some(Text { key: e.key.clone().unwrap_or_default(), en: e.message.clone(), args: Default::default() }),
            ),
        },
        (_, Some(p)) => (
            if p.kind == ProblemKind::SignIn { AccountStatus::Expired } else { AccountStatus::NeedsAttention },
            Some(p.reason.clone()),
        ),
        // Saved by a process that is gone, or by another one that is still running.
        _ if r.volatile && !st.vault.is_volatile() => (AccountStatus::Expired, Some(session::reason_volatile())),
        _ if r.token_expires_at.unwrap_or(0) - now_ms() < RENEW_BEFORE => (
            AccountStatus::Expiring,
            Some(text!("accounts.reason.expiring", "Pumice renews this sign-in the next time you play.")),
        ),
        _ => (AccountStatus::Ok, None),
    };
    AccountInfo {
        id: r.id.clone(),
        name: r.name.clone(),
        uuid: r.id.clone(),
        kind: r.kind,
        status,
        reason,
        active: file.active.as_deref() == Some(&r.id),
        added_at: r.added_at,
        last_used: r.last_used,
        skin: r.skin.as_ref().and_then(|s| s.sha1.clone()),
        skin_variant: r.skin.as_ref().map(|s| s.variant),
        capes: r.capes.clone(),
    }
}

fn list(ctx: &Ctx) -> Result<Vec<AccountInfo>> {
    let st = state(ctx);
    let file = st.records.get()?;
    let offline_ok = offline::check_allowed(ctx, &file);
    Ok(file.accounts.iter().map(|r| info(&st, &file, r, &offline_ok)).collect())
}

fn one(ctx: &Ctx, id: &str) -> Result<AccountInfo> {
    list(ctx)?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::not_found("This account was removed"))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AccountParams {
    /// Account id, UUID or player name.
    account: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct OptionalAccountParams {
    /// Account id, UUID or player name. The active account when omitted.
    #[serde(default)]
    account: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ReorderParams {
    /// Account ids in the wanted order. Accounts that are left out keep their order at the end.
    ids: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AddOfflineParams {
    /// Player name: 3 to 16 letters, digits or underscores.
    name: String,
    /// Allow names that vanilla refuses (1 to 16 characters of any kind), for servers that accept them.
    #[serde(default)]
    allow_any_name: bool,
    /// Make it the active account.
    #[serde(default = "yes")]
    set_active: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoginFlow {
    /// The system browser, which hands the result back to Pumice.
    #[default]
    Browser,
    /// A short code typed on any device. For machines without a browser.
    Device,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct LoginParams {
    #[serde(default)]
    flow: LoginFlow,
    /// Open the address in the system browser. Default: yes for `browser`, no for `device`.
    #[serde(default)]
    open_browser: Option<bool>,
    /// Make the account the active one when the sign-in succeeds.
    #[serde(default = "yes")]
    set_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginStart {
    /// Also the id of the task that reports progress. Its result is the new `AccountInfo`.
    pub login_id: String,
    /// The page to visit.
    pub url: String,
    /// The code to type on that page. Only for the `device` flow.
    pub user_code: Option<String>,
    pub expires_at: i64,
    /// False when the page has to be opened by hand.
    pub browser_opened: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct LoginCancelParams {
    /// The `loginId` returned by `accounts.login`.
    login_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountsStatus {
    /// Microsoft sign-in can be used.
    pub sign_in_available: bool,
    pub client_id_source: Option<ClientIdSource>,
    /// Why sign-in is not available.
    pub reason: Option<Text>,
    /// How to configure it.
    pub docs_url: String,
    /// How sign-ins are saved on this computer.
    pub storage: StorageStatus,
    /// A Microsoft account that owns the game was added on this installation at least once.
    pub ownership_verified: bool,
    pub offline_allowed: bool,
    /// What is missing before offline accounts can be used.
    pub offline_reason: Option<Text>,
    /// Id of the active account.
    pub active: Option<String>,
    pub count: usize,
}

fn as_text(e: &Error) -> Text {
    let en = match &e.hint {
        Some(h) => format!("{}. {h}", e.message),
        None => e.message.clone(),
    };
    Text { key: e.key.clone().unwrap_or_default(), en, args: Default::default() }
}

async fn status(ctx: Ctx) -> Result<AccountsStatus> {
    let st = state(&ctx);
    let file = st.records.get()?;
    let offline = offline::check_allowed(&ctx, &file);
    let client = msa::require_client_id(&ctx);
    let vault = st.vault.clone();
    Ok(AccountsStatus {
        sign_in_available: client.is_ok(),
        client_id_source: msa::client_id(&ctx).map(|(_, s)| s),
        reason: client.err().as_ref().map(as_text),
        docs_url: DOCS.into(),
        storage: fsx::blocking(move || Ok(vault.status())).await?,
        ownership_verified: file.ownership_verified_at.is_some(),
        offline_allowed: offline.is_ok(),
        offline_reason: offline.err().as_ref().map(as_text),
        active: file.active().map(|r| r.id.clone()),
        count: file.accounts.len(),
    })
}

async fn login(ctx: Ctx, p: LoginParams) -> Result<LoginStart> {
    let client_id = msa::require_client_id(&ctx)?;
    // A second click means that the first page was lost.
    for t in ctx.tasks.list() {
        if t.kind == LOGIN && t.state == TaskState::Running {
            let _ = ctx.tasks.cancel(&t.id);
        }
    }
    let spec = TaskSpec::new(LOGIN, text!("task.accounts.login", "Signing in with Microsoft"));
    let set_active = p.set_active;
    let mut start = match p.flow {
        LoginFlow::Browser => {
            let loopback = Loopback::bind().await?;
            let challenge = Challenge::new()?;
            let url = challenge.authorize_url(&ctx.ext::<Wiring>(), &client_id, &loopback.redirect)?;
            let task = ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                t.stage(text!("task.accounts.login.browser", "Waiting for you in the browser"));
                let redirect = loopback.redirect.clone();
                let code = tokio::select! {
                    code = loopback.wait(&challenge.state) => code?,
                    _ = t.cancelled() => return Err(Error::cancelled()),
                    _ = tokio::time::sleep(BROWSER_PATIENCE) => {
                        return Err(Error::auth("Nobody finished the sign-in in the browser")
                            .key("error.accounts.loginTimeout")
                            .hint("Start again. If the browser never opens, use a code instead."));
                    }
                };
                let ms = msa::redeem_code(&ctx, &client_id, &redirect, &code, &challenge).await?;
                let id = session::sign_in(&ctx, client_id, ms, set_active, &t).await?;
                one(&ctx, &id)
            });
            LoginStart {
                login_id: task.id,
                url,
                user_code: None,
                expires_at: now_ms() + BROWSER_PATIENCE.as_millis() as i64,
                browser_opened: false,
            }
        }
        LoginFlow::Device => {
            let code = msa::device_code(&ctx, &client_id).await?;
            let (url, user_code) = (code.verification_uri.clone(), code.user_code.clone());
            let expires_at = now_ms() + code.expires_in as i64 * 1000;
            let task = ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                t.stage(text!("task.accounts.login.device", "Waiting for you to enter the code"));
                let ms = msa::poll_device(&ctx, &client_id, &code, &t).await?;
                let id = session::sign_in(&ctx, client_id, ms, set_active, &t).await?;
                one(&ctx, &id)
            });
            LoginStart { login_id: task.id, url, user_code: Some(user_code), expires_at, browser_opened: false }
        }
    };
    if p.open_browser.unwrap_or(p.flow == LoginFlow::Browser) {
        let (open, url) = (ctx.ext::<Wiring>().open_url.clone(), start.url.clone());
        // Not fatal: the address is in the answer and can be opened by hand.
        match fsx::blocking(move || open(&url)).await {
            Ok(()) => start.browser_opened = true,
            Err(e) => tracing::warn!("{e}"),
        }
    }
    Ok(start)
}

fn login_cancel(ctx: &Ctx, id: &str) -> Result<()> {
    let task = ctx.tasks.get(id)?;
    if task.kind != LOGIN {
        return Err(Error::not_found("There is no sign-in with that id"));
    }
    ctx.tasks.cancel(id)
}

fn add_offline(ctx: &Ctx, p: &AddOfflineParams) -> Result<AccountInfo> {
    let name = if p.allow_any_name { p.name.as_str() } else { p.name.trim() };
    offline::check_name(name, p.allow_any_name)?;
    let id = offline::uuid_of(name).to_string();
    state(ctx).records.update(|f| {
        offline::check_allowed(ctx, f)?;
        // The name decides the UUID, so adding it twice is the same account.
        if !f.accounts.iter().any(|r| r.id == id) {
            f.accounts.push(Record {
                id: id.clone(),
                kind: AccountKind::Offline,
                name: name.to_owned(),
                added_at: now_ms(),
                last_used: None,
                token_expires_at: None,
                volatile: false,
                problem: None,
                skin: None,
                capes: vec![],
                skin_instances: vec![],
            });
        }
        if p.set_active || f.active().is_none() {
            f.active = Some(id.clone());
        }
        Ok(())
    })?;
    changed(ctx);
    one(ctx, &id)
}

async fn remove(ctx: Ctx, p: AccountParams) -> Result<Vec<AccountInfo>> {
    let r = state(&ctx).records.get()?.find(&p.account)?.clone();
    if r.kind == AccountKind::Offline && !r.skin_instances.is_empty() {
        skins::forget_offline_skin(&ctx, &r.id).await;
    }
    if r.kind == AccountKind::Microsoft {
        // First, so that a failure cannot leave a token without an owner.
        session::forget_tokens(&ctx, &r.id).await?;
    }
    state(&ctx).records.update(|f| {
        let at = f.accounts.iter().position(|a| a.id == r.id);
        f.accounts.retain(|a| a.id != r.id);
        if f.active.as_deref() == Some(&r.id) {
            // The neighbour takes over.
            let next = at.map_or(0, |i| i.min(f.accounts.len().saturating_sub(1)));
            f.active = f.accounts.get(next).map(|a| a.id.clone());
        }
        Ok(())
    })?;
    changed(&ctx);
    list(&ctx)
}

pub fn register(r: &mut Registry) {
    r.add(
        "accounts.list",
        Scope::AccountsRead,
        "All accounts in the user's order, with their status. Never contains tokens and never opens the keychain.",
        |ctx: Ctx, _: NoParams| async move { list(&ctx) },
    );
    r.add(
        "accounts.status",
        Scope::AccountsRead,
        "Whether Microsoft sign-in is configured, how sign-ins are saved, and whether offline accounts may be used.",
        |ctx: Ctx, _: NoParams| status(ctx),
    );
    r.add(
        "accounts.setActive",
        Scope::AccountsWrite,
        "Choose the account used to play by default.",
        |ctx: Ctx, p: AccountParams| async move {
            let id = state(&ctx).records.update(|f| {
                let id = f.find(&p.account)?.id.clone();
                f.active = Some(id.clone());
                Ok(id)
            })?;
            changed(&ctx);
            one(&ctx, &id)
        },
    );
    r.add(
        "accounts.reorder",
        Scope::AccountsWrite,
        "Change the order of the account list.",
        |ctx: Ctx, p: ReorderParams| async move {
            state(&ctx).records.update(|f| {
                let rank = |r: &Record| p.ids.iter().position(|id| *id == r.id).unwrap_or(usize::MAX);
                f.accounts.sort_by_key(rank);
                Ok(())
            })?;
            changed(&ctx);
            list(&ctx)
        },
    );
    r.add(
        "accounts.remove",
        Scope::AccountsWrite,
        "Remove an account from this computer and forget its sign-in. The Microsoft account itself is not touched.",
        remove,
    )
    .destructive();
    r.add("accounts.addOffline", Scope::AccountsWrite, "Add an offline account for single player and offline-mode servers. Needs a verified owner on this installation, or the `ownsGame` confirmation when sign-in is not configured in the build.", |ctx: Ctx, p: AddOfflineParams| async move { add_offline(&ctx, &p) });
    r.add("accounts.login", Scope::AccountsWrite, "Start signing in with Microsoft, in the browser or with a code. Follow the task whose id is `loginId`. Replaces a sign-in that is still waiting.", login);
    r.add(
        "accounts.loginCancel",
        Scope::AccountsWrite,
        "Stop waiting for a sign-in.",
        |ctx: Ctx, p: LoginCancelParams| async move {
            login_cancel(&ctx, &p.login_id)?;
            Ok(Ok_::Yes)
        },
    );
    r.add("accounts.refresh", Scope::AccountsWrite, "Renew the sign-in of a Microsoft account now, and update its name, skin and capes. The result of the task is the `AccountInfo`.", |ctx: Ctx, p: OptionalAccountParams| async move {
        let r = pick(&ctx, p.account.as_deref())?;
        let spec = TaskSpec::new("accounts.refresh", text!("task.accounts.refresh", "Renewing the sign-in of {name}", name = r.name)).subject(r.id.clone());
        Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
            if r.kind == AccountKind::Microsoft {
                session::renew(&ctx, &r.id, &t).await?;
                skins::adopt_quietly(&ctx, &r.id).await;
            }
            one(&ctx, &r.id)
        }))
    });
}

/// The account named by the caller, or the active one.
pub fn pick(ctx: &Ctx, account: Option<&str>) -> Result<Record> {
    let file = state(ctx).records.get()?;
    match account {
        Some(a) => file.find(a).cloned(),
        None => file.active().cloned().ok_or_else(|| {
            Error::not_found("There is no active account").key("error.accounts.none").hint("Add an account first.")
        }),
    }
}
