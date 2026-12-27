//! `hosting.*` and `tunnels.*`.

use crate::backup::{self, HostBackup, HostBackupReason, HostRestored};
use crate::content::{self, ServerContentChange, ServerPick, ServerSearchParams};
use crate::create::{self, ChangeVersionParams, CreateServerParams, CreatedServer, PreviewModsParams, UpdateServerParams};
use crate::live::{self, HostLogLine};
use crate::model::*;
use crate::players::{self, PlayerAction};
use crate::ports::PortsParams;
use crate::properties::{self, Properties, PropertiesView};
use crate::sides::PlannedMod;
use crate::software;
use crate::tunnels::{self, StartTunnelParams, TunnelKind, TunnelStatus, TunnelTarget};
use crate::{complete, crash, eula, flags, ports, process, quitting, store};
use pumice_base::prelude::*;
use pumice_game::tuning::hardware::Hardware;
use std::collections::BTreeMap;

/// Longest answer of `hosting.log`.
const MAX_LINES: usize = 2000;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerParams {
    /// Id or exact name.
    pub server: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerVersionsParams {
    pub software: Software,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerBuildsParams {
    pub software: Software,
    pub mc_version: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteServerParams {
    pub server: String,
    /// Also move the backups to the trash.
    #[serde(default)]
    pub with_backups: bool,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DuplicateServerParams {
    pub server: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AcceptEulaParams {
    pub server: String,
    /// The user read and accepts <https://www.minecraft.net/eula>.
    pub accept: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerCommandParams {
    pub server: String,
    /// One command, with or without a slash.
    pub line: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerCompleteParams {
    pub server: String,
    /// What was typed so far.
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerLogParams {
    pub server: String,
    /// Only lines after this number.
    #[serde(default)]
    pub after: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ServerLog {
    pub lines: Vec<HostLogLine>,
    /// Pass as `after` to get what follows. Live lines arrive as events on `serverLog:<id>`.
    pub next: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerStatusParams {
    pub server: String,
    /// Also ask the server how long its ticks take. The answer is in the next status.
    #[serde(default)]
    pub measure: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetPropertiesParams {
    pub server: String,
    /// Key to new value; null puts the default back.
    pub values: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayerActionParams {
    pub server: String,
    pub player: String,
    pub action: PlayerAction,
    /// Shown to players who are kicked or banned.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WhitelistParams {
    pub server: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstallContentParams {
    pub server: String,
    pub picks: Vec<ServerPick>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RemoveContentParams {
    pub server: String,
    /// Paths from `hosting.content.list`.
    pub paths: Vec<String>,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateContentParams {
    pub server: String,
    /// Paths from `hosting.content.list`. Empty for everything that is not pinned.
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ToggleContentParams {
    pub server: String,
    pub paths: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddFileParams {
    pub server: String,
    /// A .jar file on this computer.
    pub path: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BackupParams {
    pub server: String,
    /// A name keeps the backup from being removed automatically.
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BackupRef {
    pub server: String,
    pub backup: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteBackupParams {
    pub server: String,
    pub backup: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LabelBackupParams {
    pub server: String,
    pub backup: String,
    /// Null or empty removes the name.
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QuittingParams {
    pub choice: quitting::WhenQuitting,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ForgetTunnelParams {
    pub kind: TunnelKind,
}

async fn view(ctx: &Ctx, s: Server) -> ServerView {
    process::attach(ctx, &s).await;
    let status = process::decorate(ctx, &s, live::of(ctx, &s.id).status());
    ServerView { server: s, status }
}

pub fn register(r: &mut Registry) {
    use Scope::{Hosting, System};

    r.add("hosting.software", Hosting, "Kinds of servers, with one sentence about each.", |_, _: NoParams| async { Ok(software::all()) });
    r.add(
        "hosting.versions",
        Hosting,
        "Minecraft versions a kind of server exists for, newest first.",
        |c, p: ServerVersionsParams| async move { software::versions(&c, p.software).await },
    );
    r.add(
        "hosting.builds",
        Hosting,
        "Builds or loader versions of a kind of server for one Minecraft version, newest first. Empty when there is nothing to choose.",
        |c, p: ServerBuildsParams| async move { software::builds(&c, p.software, &p.mc_version).await },
    );
    r.add("hosting.ports", Hosting, "Free network ports to choose from.", |c, p: PortsParams| async move {
        let own = p.server.as_deref().map(|s| store::find(&c, s)).transpose()?;
        fsx::blocking(move || {
            let others: Vec<(u16, String)> =
                store::list(&c).into_iter().filter(|s| own.as_ref().is_none_or(|o| o.id != s.id)).map(|s| (s.port, s.name)).collect();
            ports::offer(&others, own.map(|o| o.port), p.check)
        })
        .await
    });
    r.add(
        "hosting.previewMods",
        Hosting,
        "Which mods of an instance belong on a server made from it, and why the others stay out.",
        |c, p: PreviewModsParams| async move { create::preview_mods(&c, p).await },
    )
    .yields::<Vec<PlannedMod>>();

    r.add(
        "hosting.create",
        Hosting,
        "Create a server, also from an instance or with an existing world. Needs the user's explicit consent to the Minecraft EULA.",
        |c, p: CreateServerParams| async move { create::create(&c, p).await },
    )
    .yields::<CreatedServer>();
    r.add("hosting.list", Hosting, "All servers with their state, last used first.", |c, _: NoParams| async move {
        let ctx = c.clone();
        let all = fsx::blocking(move || Ok(store::list(&ctx))).await?;
        let mut out = Vec::with_capacity(all.len());
        for s in all {
            out.push(view(&c, s).await);
        }
        Ok(out)
    });
    r.add("hosting.get", Hosting, "One server with its state.", |c, p: ServerParams| async move {
        Ok(view(&c, store::find(&c, &p.server)?).await)
    });
    r.add("hosting.update", Hosting, "Change the name, memory, port, Java or habits of a server.", |c, p: UpdateServerParams| async move {
        create::update(&c, p).await
    });
    r.add(
        "hosting.changeVersion",
        Hosting,
        "Update, switch or repair the server software, after a backup.",
        |c, p: ChangeVersionParams| async move { create::change_version(&c, p).await },
    )
    .yields::<Server>();
    r.add("hosting.duplicate", Hosting, "Copy a stopped server.", |c, p: DuplicateServerParams| async move {
        create::duplicate(&c, &p.server, p.name).await
    })
    .yields::<Server>();
    r.add("hosting.delete", Hosting, "Move a server and its world to the trash.", |c, p: DeleteServerParams| async move {
        create::delete(&c, &p.server, p.with_backups, p.permanent).await?;
        Ok(Ok_::Yes)
    })
    .destructive();
    r.add("hosting.openFolder", System, "Show the files of a server.", |c, p: ServerParams| async move {
        let s = store::find(&c, &p.server)?;
        fsx::open_path(&store::dir(&c, &s.id))?;
        Ok(Ok_::Yes)
    });
    r.add(
        "hosting.acceptEula",
        Hosting,
        "Accept the Minecraft EULA for a server. Only after the user said so.",
        |c, p: AcceptEulaParams| async move {
            let s = store::find(&c, &p.server)?;
            if !p.accept {
                return Err(eula::required());
            }
            eula::accept(&store::dir(&c, &s.id))?;
            Ok(Ok_::Yes)
        },
    );
    r.add("hosting.javaOptions", Hosting, "Memory and Java options the next start will use, and why.", |c, p: ServerParams| async move {
        Ok(flags::plan(&store::find(&c, &p.server)?, &Hardware::read(false)))
    });

    r.add(
        "hosting.start",
        Hosting,
        "Start a server. The task ends when players can join, or says why not.",
        |c, p: ServerParams| async move { process::start(&c, &p.server).await },
    )
    .yields::<HostStatus>();
    r.add("hosting.stop", Hosting, "Save and stop a server.", |c, p: ServerParams| async move { process::stop(&c, &p.server).await })
        .yields::<HostStatus>();
    r.add("hosting.restart", Hosting, "Stop a server and start it again.", |c, p: ServerParams| async move {
        process::restart(&c, &p.server).await
    })
    .yields::<HostStatus>();
    r.add("hosting.kill", Hosting, "End a server at once. What was not saved is lost.", |c, p: ServerParams| async move {
        process::kill(&c, &p.server).await
    })
    .destructive();
    r.add("hosting.command", Hosting, "Type a command into the console of a server.", |c, p: ServerCommandParams| async move {
        process::command(&c, &p.server, &p.line).await?;
        Ok(Ok_::Yes)
    });
    r.add("hosting.complete", Hosting, "Suggestions for the last word of a command.", |c, p: ServerCompleteParams| async move {
        let s = store::find(&c, &p.server)?;
        let players: Vec<String> = live::of(&c, &s.id).status().players.into_iter().map(|p| p.name).collect();
        Ok(complete::complete(&s, &players, &p.text))
    });
    r.add("hosting.log", Hosting, "Last lines of the log of a server.", |c, p: ServerLogParams| async move {
        let s = store::find(&c, &p.server)?;
        process::attach(&c, &s).await;
        let (lines, next) = live::of(&c, &s.id).lines(p.after, MAX_LINES);
        Ok(ServerLog { lines, next })
    });
    r.add("hosting.status", Hosting, "What a server is doing: players, speed, memory, addresses.", |c, p: ServerStatusParams| async move {
        process::status(&c, &p.server, p.measure).await
    });

    r.add(
        "hosting.crash",
        Hosting,
        "Explain in plain words why a server stopped, or what is wrong while it runs, with fixes.",
        |c, p: ServerParams| async move {
            let s = store::find(&c, &p.server)?;
            process::attach(&c, &s).await;
            // The files in the folder count, not what was known about them.
            content::list(&c, &s).await?;
            let s = store::get(&c, &s.id)?;
            fsx::blocking(move || crash::explain(&c, &s)).await
        },
    );

    r.add(
        "hosting.quitting",
        Hosting,
        "What ends for friends when Pumice closes, and what the user wants to happen then.",
        |c, _: NoParams| async move { Ok(quitting::QuittingView { choice: quitting::choice(&c), hosted: quitting::hosted(&c) }) },
    );
    r.add("hosting.setQuitting", System, "Choose what happens to running servers when Pumice closes.", |c, p: QuittingParams| async move {
        quitting::set_choice(&c, p.choice)?;
        Ok(Ok_::Yes)
    });

    r.add("hosting.properties", Hosting, "Settings of server.properties as a form.", |c, p: ServerParams| async move {
        let s = store::find(&c, &p.server)?;
        let waiting = !live::of(&c, &s.id).state.lock().pending.is_empty();
        let file = store::dir(&c, &s.id).join("server.properties");
        let props = Properties::load(&file)?;
        Ok::<PropertiesView, Error>(properties::view(&props, &s.mc_version, waiting))
    });
    r.add(
        "hosting.setProperties",
        Hosting,
        "Change settings of server.properties. A running server takes them over on its next start.",
        |c, p: SetPropertiesParams| async move {
            let s = store::find(&c, &p.server)?;
            create::set_properties(&c, &s, p.values).await?;
            let s = store::get(&c, &s.id)?;
            let waiting = !live::of(&c, &s.id).state.lock().pending.is_empty();
            Ok::<PropertiesView, Error>(properties::view(
                &Properties::load(&store::dir(&c, &s.id).join("server.properties"))?,
                &s.mc_version,
                waiting,
            ))
        },
    );
    r.add("hosting.players", Hosting, "Who is online, invited, an operator or banned.", |c, p: ServerParams| async move {
        players::view(&c, &store::find(&c, &p.server)?).await
    });
    r.add(
        "hosting.playerAction",
        Hosting,
        "Invite, promote, kick or ban a player, and take it back.",
        |c, p: PlayerActionParams| async move {
            players::act(&c, &store::find(&c, &p.server)?, p.player.trim(), p.action, p.reason.as_deref()).await
        },
    );
    r.add("hosting.whitelist", Hosting, "Only let invited players in, or everyone.", |c, p: WhitelistParams| async move {
        players::set_whitelist(&c, &store::find(&c, &p.server)?, p.enabled).await
    });

    r.add("hosting.content.search", Hosting, "Search plugins or mods that run on a server.", |c, p: ServerSearchParams| async move {
        content::search(&c, p).await
    });
    r.add(
        "hosting.content.install",
        Hosting,
        "Install plugins or mods with everything they need.",
        |c, p: InstallContentParams| async move { content::install(&c, &p.server, p.picks).await },
    )
    .yields::<ServerContentChange>();
    r.add("hosting.content.list", Hosting, "Plugins or mods of a server.", |c, p: ServerParams| async move {
        content::list(&c, &store::find(&c, &p.server)?).await
    });
    r.add("hosting.content.toggle", Hosting, "Switch plugins or mods on or off.", |c, p: ToggleContentParams| async move {
        content::toggle(&c, &store::find(&c, &p.server)?, p.paths, p.enabled).await
    });
    r.add(
        "hosting.content.remove",
        Hosting,
        "Move plugins or mods to the trash. Their settings stay.",
        |c, p: RemoveContentParams| async move { content::remove(&c, &store::find(&c, &p.server)?, p.paths, p.permanent).await },
    )
    .destructive();
    r.add("hosting.content.checkUpdates", Hosting, "Look for newer versions of plugins or mods.", |c, p: ServerParams| async move {
        content::check_updates(&c, &store::find(&c, &p.server)?).await
    });
    r.add("hosting.content.update", Hosting, "Update plugins or mods.", |c, p: UpdateContentParams| async move {
        content::update(&c, &p.server, p.paths).await
    })
    .yields::<ServerContentChange>();
    r.add("hosting.content.addFile", System, "Add a plugin or mod from this computer.", |c, p: AddFileParams| async move {
        content::add_file(&c, &store::find(&c, &p.server)?, p.path).await
    });

    r.add("hosting.backup", Hosting, "Back up a server, also while it runs.", |c, p: BackupParams| async move {
        let s = store::find(&c, &p.server)?;
        process::attach(&c, &s).await;
        backup::spawn(&c, &s, HostBackupReason::Manual, p.label)
    })
    .yields::<HostBackup>();
    r.add("hosting.backups", Hosting, "Backups of a server, newest first.", |c, p: ServerParams| async move {
        let s = store::find(&c, &p.server)?;
        fsx::blocking(move || Ok(backup::list(&c, &s.id))).await
    });
    r.add(
        "hosting.restoreBackup",
        Hosting,
        "Go back to a backup. What is there now becomes a backup itself.",
        |c, p: BackupRef| async move {
            let s = store::find(&c, &p.server)?;
            process::ensure_stopped(&c, &s).await?;
            process::ensure_free(&c, &s)?;
            let spec =
                TaskSpec::new("hosting.files.restore", text!("hosting.task.restore", "Restoring {name}", name = s.name)).subject(&s.id);
            Ok(c.tasks.spawn(&c, spec, move |c, t| async move { backup::restore(&c, &s.id, &p.backup, &t).await }))
        },
    )
    .yields::<HostRestored>();
    r.add("hosting.labelBackup", Hosting, "Name a backup to keep it, or take the name away.", |c, p: LabelBackupParams| async move {
        backup::set_label(&c, &store::find(&c, &p.server)?.id, &p.backup, p.label)
    });
    r.add("hosting.deleteBackup", Hosting, "Move a backup to the trash.", |c, p: DeleteBackupParams| async move {
        let id = store::find(&c, &p.server)?.id;
        fsx::blocking(move || backup::delete(&c, &id, &p.backup, p.permanent)).await?;
        Ok(Ok_::Yes)
    })
    .destructive();

    r.add(
        "tunnels.options",
        Hosting,
        "Ways to let friends in, best first for this network, and what each one means.",
        |c, p: TunnelTarget| async move { tunnels::options(&c, &p).await },
    );
    r.add(
        "tunnels.start",
        Hosting,
        "Open a server or a world to friends. Needs the user's consent the first time.",
        |c, p: StartTunnelParams| async move { tunnels::start(&c, p).await },
    )
    .yields::<TunnelStatus>();
    r.add("tunnels.stop", Hosting, "Close a tunnel.", |c, p: TunnelTarget| async move {
        tunnels::stop(&c, &p).await?;
        Ok(Ok_::Yes)
    });
    r.add("tunnels.status", Hosting, "Open tunnels with their addresses.", |c, _: NoParams| async move { Ok(tunnels::status(&c)) });
    r.add("tunnels.test", Hosting, "Try to reach the public address, and explain what is wrong.", |c, p: TunnelTarget| async move {
        tunnels::test(&c, &p).await
    });
    r.add("tunnels.lanGames", Hosting, "Worlds that are open to the network right now. Takes three seconds.", |_, _: NoParams| async {
        tunnels::lan::listen().await
    });
    r.add(
        "tunnels.forget",
        Hosting,
        "Take back the consent to a tunnel service, and remove its keys and programs.",
        |c, p: ForgetTunnelParams| async move {
            tunnels::forget(&c, p.kind).await?;
            Ok(Ok_::Yes)
        },
    );
}
