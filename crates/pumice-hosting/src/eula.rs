//! Mojang's licence for running a server. Only the user can accept it.

use crate::properties::Properties;
use pumice_base::prelude::*;

pub const LINK: &str = "https://www.minecraft.net/eula";

pub fn accepted(dir: &Path) -> bool {
    Properties::load(&dir.join("eula.txt")).is_ok_and(|p| p.flag("eula", false))
}

/// The error for everyone who did not say yes.
pub fn required() -> Error {
    Error::denied("To run a server you have to accept Mojang's licence, the Minecraft EULA")
        .key("error.hosting.eula")
        .hint(format!("Read it at {LINK} and confirm that you accept it."))
        .details(json!({ "url": LINK, "needs": "acceptEula" }))
}

/// Call only with an explicit yes from the user.
pub fn accept(dir: &Path) -> Result<()> {
    let date = pumice_base::chrono::Utc::now().format("%Y-%m-%d");
    fsx::write_atomic(&dir.join("eula.txt"), format!("# Accepted by the user in Pumice on {date}: {LINK}\neula=true\n").as_bytes())
}
