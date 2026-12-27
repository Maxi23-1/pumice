//! Companies that run servers for others. Pumice only opens their websites: none of the free ones
//! offers a way in for programs, and their rules forbid to automate the website.

use pumice_base::prelude::*;

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalHost {
    pub id: String,
    pub name: String,
    pub url: String,
    pub about: Text,
    /// What to know before choosing it.
    pub notes: Vec<Text>,
    pub free: bool,
}

pub fn all() -> Vec<ExternalHost> {
    let host = |id: &str, name: &str, url: &str, free, about, notes| ExternalHost {
        id: id.into(),
        name: name.into(),
        url: url.into(),
        about,
        notes,
        free,
    };
    vec![
        host(
            "aternos",
            "Aternos",
            "https://aternos.org/servers/",
            true,
            text!("hosting.host.aternos", "Free servers paid for by ads. They run on their computers, not on yours."),
            vec![
                text!("hosting.host.aternos.sleep", "The server sleeps when nobody plays, and there can be a queue to start it."),
                text!(
                    "hosting.host.aternos.rules",
                    "Aternos does not allow programs to control its website, so Pumice only opens it. Never give your Aternos password or cookies to a tool that promises to do it."
                ),
                text!("hosting.host.aternos.list", "Add the address of your server to the server list to see here when it is online."),
            ],
        ),
        host(
            "exaroton",
            "exaroton",
            "https://exaroton.com",
            false,
            text!("hosting.host.exaroton", "Paid servers from the makers of Aternos, billed by the minute."),
            vec![text!("hosting.host.exaroton.note", "You only pay while the server runs.")],
        ),
        host(
            "realms",
            "Minecraft Realms",
            "https://www.minecraft.net/realms",
            false,
            text!("hosting.host.realms", "Mojang's own small servers, a monthly subscription."),
            vec![text!("hosting.host.realms.note", "The easiest to share, but without plugins or mods.")],
        ),
    ]
}
