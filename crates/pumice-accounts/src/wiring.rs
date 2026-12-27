//! Everything the crate reaches for outside itself, in one place that tests can replace.

use crate::vault::KeySource;
use pumice_base::prelude::*;
use std::time::Duration;

/// Where the services live. All `https` in production.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// Base of `/authorize`, `/devicecode` and `/token`.
    pub microsoft: String,
    pub xbox: String,
    pub xsts: String,
    /// Base of the Minecraft services API.
    pub minecraft: String,
    /// Base of the public session server.
    pub session: String,
    /// Base of the texture CDN.
    pub textures: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            // Personal accounts only: work and school accounts cannot own Minecraft.
            microsoft: "https://login.microsoftonline.com/consumers/oauth2/v2.0".into(),
            xbox: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            minecraft: "https://api.minecraftservices.com".into(),
            session: "https://sessionserver.mojang.com".into(),
            textures: "https://textures.minecraft.net".into(),
        }
    }
}

type OpenUrl = Arc<dyn Fn(&str) -> Result<()> + Send + Sync>;

/// Install another value with `ctx.set_ext(Wiring { .. })` before the first account method runs.
#[derive(Clone)]
pub struct Wiring {
    pub endpoints: Endpoints,
    pub keys: KeySource,
    /// Client id compiled into this build.
    pub build_client_id: Option<String>,
    pub open_url: OpenUrl,
    /// Length of one "second" of the device code polling interval.
    pub poll_second: Duration,
}

impl Default for Wiring {
    fn default() -> Self {
        Self {
            endpoints: Endpoints::default(),
            keys: KeySource::from_env(),
            build_client_id: option_env!("PUMICE_MSA_CLIENT_ID").map(str::to_owned),
            open_url: Arc::new(open_in_browser),
            poll_second: Duration::from_secs(1),
        }
    }
}

/// Hand an address to the system browser. No shell is involved, so `&` in the address is safe.
fn open_in_browser(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(Error::invalid("Only https addresses are opened"));
    }
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .ctx("Opening the browser")
}
