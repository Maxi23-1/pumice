//! Microsoft sign-in: authorization code with PKCE, device code, and refresh.

use crate::http;
use crate::secret::Secret;
use crate::vault::random;
use crate::wiring::Wiring;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use pumice_base::prelude::*;
use pumice_base::reqwest::Method;
use sha2::{Digest, Sha256};

const WHO: &str = "Microsoft";
const SCOPE: &str = "XboxLive.signin offline_access";
pub const DOCS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/microsoft-login.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClientIdSource {
    /// `modules.accounts.clientId` in the settings.
    Settings,
    /// `PUMICE_MSA_CLIENT_ID` when the program was compiled.
    Build,
}

/// The application id used for new sign-ins. Pumice never falls back to another launcher's id.
pub fn client_id(ctx: &Ctx) -> Option<(String, ClientIdSource)> {
    let from_settings = ctx
        .settings
        .get()
        .modules
        .get("accounts")
        .and_then(|m| m.get("clientId")?.as_str().map(|s| s.trim().to_owned()))
        .filter(|s| !s.is_empty());
    match from_settings {
        Some(id) => Some((id, ClientIdSource::Settings)),
        None => ctx
            .ext::<Wiring>()
            .build_client_id
            .as_ref()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(|id| (id, ClientIdSource::Build)),
    }
}

/// Azure application ids are UUIDs.
pub fn valid_client_id(id: &str) -> bool {
    id.len() == 36 && uuid::Uuid::try_parse(id).is_ok()
}

pub fn require_client_id(ctx: &Ctx) -> Result<String> {
    match client_id(ctx) {
        Some((id, _)) if valid_client_id(&id) => Ok(id),
        Some(_) => Err(Error::invalid("The Microsoft client id is not valid")
            .key("error.accounts.badClientId")
            .hint("It looks like 00000000-0000-0000-0000-000000000000 and comes from the Azure portal.")
            .details(json!({ "url": DOCS }))),
        None => Err(Error::unsupported("Microsoft sign-in is not configured in this build of Pumice")
            .key("error.accounts.notConfigured")
            .hint("Use an official build, or follow docs/microsoft-login.md to set your own client id.")
            .details(json!({ "url": DOCS }))),
    }
}

/// PKCE verifier and `state` of one browser sign-in.
pub struct Challenge {
    verifier: Secret<String>,
    pub state: String,
}

impl Challenge {
    pub fn new() -> Result<Self> {
        Ok(Self {
            verifier: URL_SAFE_NO_PAD.encode(random::<32>()?).into(),
            state: URL_SAFE_NO_PAD.encode(random::<16>()?),
        })
    }

    pub fn authorize_url(&self, wiring: &Wiring, client_id: &str, redirect: &str) -> Result<String> {
        let mut u = url::Url::parse(&format!("{}/authorize", wiring.endpoints.microsoft))?;
        u.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect)
            .append_pair("response_mode", "query")
            .append_pair("scope", SCOPE)
            .append_pair("state", &self.state)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.expose())))
            .append_pair("code_challenge_method", "S256")
            // Without this, the browser silently reuses whoever is signed in already.
            .append_pair("prompt", "select_account");
        Ok(u.into())
    }
}

#[derive(Debug, Deserialize)]
pub struct MsTokens {
    pub access_token: Secret<String>,
    /// Rotates on every use.
    pub refresh_token: Option<Secret<String>>,
}

/// What the token endpoint said, reduced to what callers act on.
#[derive(Debug)]
pub enum Refusal {
    /// Device code: the user has not finished yet.
    Pending,
    SlowDown,
    Declined,
    Expired,
    /// The code or the refresh token is no longer good.
    NeedsSignIn,
    Failed(Error),
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        Refusal::Failed(e)
    }
}

async fn token(ctx: &Ctx, form: &[(&str, &str)], attempts: u32) -> Result<MsTokens, Refusal> {
    let url = format!("{}/token", ctx.ext::<Wiring>().endpoints.microsoft);
    let r = http::send(ctx.net.request(Method::POST, &url).form(form), WHO, attempts).await?;
    if r.ok() { Ok(r.parse(WHO)?) } else { Err(refusal(&r)) }
}

fn refusal(r: &http::Reply) -> Refusal {
    let Some(body) = r.json::<Value>() else { return Refusal::Failed(r.failure(WHO)) };
    match body["error"].as_str().unwrap_or_default() {
        "authorization_pending" => Refusal::Pending,
        "slow_down" => Refusal::SlowDown,
        "authorization_declined" | "access_denied" => Refusal::Declined,
        "expired_token" | "code_expired" => Refusal::Expired,
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" | "bad_verification_code" => {
            Refusal::NeedsSignIn
        }
        "temporarily_unavailable" | "server_error" => Refusal::Failed(
            Error::network("Microsoft is having problems right now")
                .key("error.accounts.serviceDown")
                .hint("This is not a problem with your account. Try again later."),
        ),
        // The rest means that the application registration is wrong. Players cannot fix that, so
        // name the Azure code for whoever can. The description itself is not quoted.
        other => {
            let name =
                !other.is_empty() && other.len() < 40 && other.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            let code = body["error_description"]
                .as_str()
                .and_then(azure_code)
                .unwrap_or_else(|| if name { other.to_owned() } else { "unknown error".into() });
            Refusal::Failed(
                Error::external(format!("Microsoft does not accept this build of Pumice ({code})"))
                    .key("error.accounts.appRejected")
                    .hint("The Microsoft sign-in of this build is not set up correctly. Report it to whoever made it.")
                    .details(json!({ "code": code, "url": DOCS })),
            )
        }
    }
}

fn azure_code(description: &str) -> Option<String> {
    let digits: String = description.split_once("AADSTS")?.1.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| format!("AADSTS{digits}"))
}

pub async fn redeem_code(
    ctx: &Ctx,
    client_id: &str,
    redirect: &str,
    code: &Secret<String>,
    challenge: &Challenge,
) -> Result<MsTokens> {
    let form = [
        ("client_id", client_id),
        ("grant_type", "authorization_code"),
        ("code", code.expose().as_str()),
        ("redirect_uri", redirect),
        ("code_verifier", challenge.verifier.expose().as_str()),
    ];
    // A code works once, so there is no second attempt.
    token(ctx, &form, 1).await.map_err(|r| match r {
        Refusal::Failed(e) => e,
        _ => {
            Error::auth("Microsoft did not accept this sign-in").key("error.accounts.codeRejected").hint("Start again.")
        }
    })
}

pub async fn refresh(ctx: &Ctx, client_id: &str, refresh: &Secret<String>) -> Result<MsTokens, Refusal> {
    let form = [
        ("client_id", client_id),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh.expose()),
        ("scope", SCOPE),
    ];
    // The previous refresh token stays valid, so repeating the request is safe.
    token(ctx, &form, 2).await
}

#[derive(Debug, Deserialize)]
pub struct DeviceCode {
    device_code: Secret<String>,
    pub user_code: String,
    pub verification_uri: String,
    /// Seconds.
    pub expires_in: u64,
    #[serde(default = "five")]
    interval: u64,
}

fn five() -> u64 {
    5
}

pub async fn device_code(ctx: &Ctx, client_id: &str) -> Result<DeviceCode> {
    let url = format!("{}/devicecode", ctx.ext::<Wiring>().endpoints.microsoft);
    let form = [("client_id", client_id), ("scope", SCOPE)];
    let r = http::send(ctx.net.request(Method::POST, &url).form(&form), WHO, 2).await?;
    if r.ok() {
        return r.parse(WHO);
    }
    Err(match refusal(&r) {
        Refusal::Failed(e) => e,
        _ => r.failure(WHO),
    })
}

/// Ask until the user has typed the code in, at the pace the server wants.
pub async fn poll_device(ctx: &Ctx, client_id: &str, code: &DeviceCode, task: &TaskCtx) -> Result<MsTokens> {
    let form = [
        ("client_id", client_id),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("device_code", code.device_code.expose().as_str()),
    ];
    let second = ctx.ext::<Wiring>().poll_second;
    let mut interval = code.interval.clamp(1, 60);
    let deadline = tokio::time::Instant::now() + second * u32::try_from(code.expires_in).unwrap_or(900);
    let expired = || {
        Error::auth("The code expired before it was used")
            .key("error.accounts.codeExpired")
            .hint("Start again to get a new code.")
    };
    loop {
        tokio::select! {
            _ = tokio::time::sleep(second * interval as u32) => {}
            _ = task.cancelled() => return Err(Error::cancelled()),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(expired());
        }
        match token(ctx, &form, 1).await {
            Ok(t) => return Ok(t),
            Err(Refusal::Pending) => {}
            Err(Refusal::SlowDown) => interval += 5,
            Err(Refusal::Declined) => {
                return Err(
                    Error::auth("The sign-in was declined on the Microsoft page").key("error.accounts.declined")
                );
            }
            Err(Refusal::Expired | Refusal::NeedsSignIn) => return Err(expired()),
            // A dropped connection must not lose a code the user may be typing right now.
            Err(Refusal::Failed(e)) if e.code == ErrorCode::Network => interval = (interval * 2).min(60),
            Err(Refusal::Failed(e)) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_has_pkce_and_no_secret() {
        let c = Challenge::new().unwrap();
        let url = c.authorize_url(&Wiring::default(), "id", "http://localhost:1234").unwrap();
        let u = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!(u.host_str(), Some("login.microsoftonline.com"));
        assert_eq!(q["redirect_uri"], "http://localhost:1234");
        assert_eq!(q["code_challenge"], URL_SAFE_NO_PAD.encode(Sha256::digest(c.verifier.expose())));
        assert_eq!(q["code_challenge"].len(), 43);
        assert_eq!(q["scope"], SCOPE);
        assert_eq!(q["state"], c.state);
        assert!(!url.contains(c.verifier.expose()));
        assert_ne!(Challenge::new().unwrap().state, c.state);
    }

    #[test]
    fn azure_codes() {
        assert_eq!(azure_code("AADSTS700038: 0000 is not valid").as_deref(), Some("AADSTS700038"));
        assert_eq!(azure_code("nothing here"), None);
        assert!(valid_client_id("c0a80101-1111-4222-8333-444444444444"));
        // The official launcher's id has another shape and is not ours to use.
        assert!(!valid_client_id("0000000012345678"));
    }
}
