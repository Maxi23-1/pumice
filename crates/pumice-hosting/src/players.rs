//! Who may join, who may command, and who is there.

use crate::live;
use crate::model::{OnlinePlayer, Server, ServerPhase};
use crate::properties::Properties;
use crate::{create, process, store};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListedPlayer {
    pub name: String,
    #[serde(default)]
    pub uuid: String,
    /// Operators: 1 to 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Bans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayersView {
    pub online: Vec<OnlinePlayer>,
    /// Only invited players can join.
    pub whitelist_enabled: bool,
    pub whitelist: Vec<ListedPlayer>,
    pub ops: Vec<ListedPlayer>,
    pub banned: Vec<ListedPlayer>,
    /// Everyone who was here lately.
    pub known: Vec<ListedPlayer>,
    /// Mojang confirms who the players are.
    pub accounts_checked: bool,
    pub warning: Option<Text>,
}

/// What can happen when nobody checks accounts.
pub fn offline_warning(whitelist: bool) -> Text {
    if whitelist {
        text!(
            "hosting.offline.whitelist",
            "Accounts are not checked, so anyone who knows the name of an invited player or of an operator can join as them. Only share the address with people you trust."
        )
    } else {
        text!(
            "hosting.offline.open",
            "Accounts are not checked and nobody has to be invited. Anyone who finds the address can join under any name, take over your operator rights and destroy the world. Turn on account checks or the guest list."
        )
    }
}

fn read(dir: &Path, file: &str) -> Vec<Value> {
    fsx::read_json_opt(&dir.join(file)).ok().flatten().unwrap_or_default()
}

fn listed(v: &Value) -> Option<ListedPlayer> {
    let s = |k: &str| v[k].as_str().map(str::to_string);
    Some(ListedPlayer {
        name: s("name")?,
        uuid: s("uuid").unwrap_or_default(),
        level: v["level"].as_u64().map(|l| l.min(4) as u8),
        reason: s("reason"),
    })
}

pub async fn view(ctx: &Ctx, s: &Server) -> Result<PlayersView> {
    process::attach(ctx, s).await;
    let online = live::of(ctx, &s.id).status().players;
    let dir = store::dir(ctx, &s.id);
    fsx::blocking(move || {
        let list = |f: &str| read(&dir, f).iter().filter_map(listed).collect::<Vec<_>>();
        let p = Properties::load(&dir.join("server.properties"))?;
        let whitelist_enabled = p.flag("white-list", false);
        let accounts_checked = p.flag("online-mode", true);
        Ok(PlayersView {
            online,
            whitelist_enabled,
            whitelist: list("whitelist.json"),
            ops: list("ops.json"),
            banned: list("banned-players.json"),
            known: list("usercache.json"),
            accounts_checked,
            warning: (!accounts_checked).then(|| offline_warning(whitelist_enabled)),
        })
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerAction {
    /// Put on the guest list.
    Invite,
    Uninvite,
    /// Make an operator, who can use every command.
    Op,
    Deop,
    /// Remove from the server for now.
    Kick,
    Ban,
    Unban,
}

fn check_name(name: &str) -> Result<()> {
    let body = name.strip_prefix(['.', '*']).unwrap_or(name);
    let ok = (1..=17).contains(&name.len()) && !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if ok { Ok(()) } else { Err(Error::invalid(format!("\"{name}\" is not a player name"))) }
}

pub async fn act(ctx: &Ctx, s: &Server, name: &str, action: PlayerAction, reason: Option<&str>) -> Result<PlayersView> {
    check_name(name)?;
    process::attach(ctx, s).await;
    let live = live::of(ctx, &s.id);
    // Goes into a command line: one line, no surprises.
    let reason: String = reason.unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect();
    let reason = reason.trim();
    match live.phase() {
        ServerPhase::Running => {
            let line = match action {
                PlayerAction::Invite => format!("whitelist add {name}"),
                PlayerAction::Uninvite => format!("whitelist remove {name}"),
                PlayerAction::Op => format!("op {name}"),
                PlayerAction::Deop => format!("deop {name}"),
                PlayerAction::Kick => format!("kick {name} {reason}"),
                PlayerAction::Ban => format!("ban {name} {reason}"),
                PlayerAction::Unban => format!("pardon {name}"),
            };
            process::command(ctx, &s.id, line.trim()).await?;
            // The server asks Mojang for the name and then writes its lists.
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
        ServerPhase::Starting | ServerPhase::Stopping => {
            return Err(Error::conflict("The server is starting or stopping").hint("Wait a moment and try again."));
        }
        _ if action == PlayerAction::Kick => return Err(process::not_running()),
        _ => {
            let dir = store::dir(ctx, &s.id);
            let online_mode = Properties::load(&dir.join("server.properties"))?.flag("online-mode", true);
            let removes = matches!(action, PlayerAction::Uninvite | PlayerAction::Deop | PlayerAction::Unban);
            let (name, uuid) = if removes { (name.to_string(), String::new()) } else { identify(ctx, &dir, name, online_mode).await? };
            let reason = reason.to_string();
            fsx::blocking(move || edit(&dir, &name, &uuid, action, &reason)).await?;
        }
    }
    view(ctx, s).await
}

fn edit(dir: &Path, name: &str, uuid: &str, action: PlayerAction, reason: &str) -> Result<()> {
    let (file, entry) = match action {
        PlayerAction::Invite => ("whitelist.json", Some(json!({ "uuid": uuid, "name": name }))),
        PlayerAction::Uninvite => ("whitelist.json", None),
        PlayerAction::Op => ("ops.json", Some(json!({ "uuid": uuid, "name": name, "level": 4, "bypassesPlayerLimit": false }))),
        PlayerAction::Deop => ("ops.json", None),
        PlayerAction::Ban => {
            let now = pumice_base::chrono::Local::now().format("%Y-%m-%d %H:%M:%S %z").to_string();
            let reason = if reason.is_empty() { "Banned by an operator." } else { reason };
            (
                "banned-players.json",
                Some(json!({ "uuid": uuid, "name": name, "created": now, "source": "Pumice", "expires": "forever", "reason": reason })),
            )
        }
        PlayerAction::Unban => ("banned-players.json", None),
        PlayerAction::Kick => return Ok(()),
    };
    // A damaged list is an error here, not an empty list that would then replace it.
    let mut list: Vec<Value> = fsx::read_json_opt(&dir.join(file))?.unwrap_or_default();
    list.retain(|v| !v["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)));
    list.extend(entry);
    fsx::write_json(&dir.join(file), &list)
}

/// The exact name and the id of a player: from the players who were here, or from Mojang.
async fn identify(ctx: &Ctx, dir: &Path, name: &str, online_mode: bool) -> Result<(String, String)> {
    let seen = read(dir, "usercache.json").iter().filter_map(listed).find(|p| p.name.eq_ignore_ascii_case(name) && !p.uuid.is_empty());
    if let Some(p) = seen {
        return Ok((p.name, p.uuid));
    }
    if !online_mode {
        return Ok((name.to_string(), pumice_accounts::offline_uuid(name).to_string()));
    }
    #[derive(Deserialize)]
    struct Profile {
        id: String,
        name: String,
    }
    let p: Profile = ctx.net.get_json(&format!("https://api.mojang.com/users/profiles/minecraft/{name}")).await.map_err(|e| {
        if e.code == ErrorCode::NotFound {
            Error::not_found(format!("There is no Minecraft account called \"{name}\"")).hint("Check the spelling.")
        } else {
            e
        }
    })?;
    let id = uuid::Uuid::parse_str(&p.id).map_err(|_| Error::external("Mojang sent an id that cannot be read"))?;
    Ok((p.name, id.to_string()))
}

/// Switch the guest list on or off, at once when the server runs.
pub async fn set_whitelist(ctx: &Ctx, s: &Server, enabled: bool) -> Result<PlayersView> {
    let word = if enabled { "true" } else { "false" };
    create::set_properties(ctx, s, BTreeMap::from([("white-list".to_string(), Some(word.to_string()))])).await?;
    if live::of(ctx, &s.id).phase() == ServerPhase::Running {
        process::command(ctx, &s.id, if enabled { "whitelist on" } else { "whitelist off" }).await?;
    }
    view(ctx, s).await
}
