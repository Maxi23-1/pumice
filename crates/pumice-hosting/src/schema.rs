//! The settings of `server.properties`, described for people who have never seen the file.

use pumice_base::prelude::*;
use pumice_game::platform::compare_dotted;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PropertyCategory {
    /// What the server list shows and who gets in.
    Basics,
    Gameplay,
    World,
    Performance,
    Network,
    ResourcePack,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PropertyOption {
    pub value: String,
    pub label: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PropertyKind {
    Toggle,
    Number { min: i64, max: i64 },
    Text { multiline: bool },
    Choice { options: Vec<PropertyOption> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Property {
    pub key: String,
    pub name: Text,
    pub about: Text,
    pub category: PropertyCategory,
    pub kind: PropertyKind,
    pub default: String,
    /// Only shown when asked for.
    pub advanced: bool,
    /// First version that has it.
    pub since: Option<String>,
    /// First version that no longer has it.
    pub until: Option<String>,
}

impl Property {
    pub fn check(&self, value: &str) -> Result<()> {
        let bad = |why: String| {
            Err(Error::invalid(format!("{}: {why}", self.name.en)).key("error.hosting.property").details(json!({ "key": self.key })))
        };
        match &self.kind {
            PropertyKind::Toggle if !matches!(value, "true" | "false") => bad("only true or false is possible".into()),
            PropertyKind::Number { min, max } => match value.trim().parse::<i64>() {
                Ok(n) if (*min..=*max).contains(&n) => Ok(()),
                _ => bad(format!("a whole number from {min} to {max} is needed")),
            },
            PropertyKind::Choice { options } if !options.iter().any(|o| o.value == value) => {
                bad(format!("possible values are {}", options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>().join(", ")))
            }
            _ if value.len() > 4096 => bad("the text is too long".into()),
            _ => Ok(()),
        }
    }

    fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }
    fn since(mut self, v: &str) -> Self {
        self.since = Some(v.into());
        self
    }
    fn until(mut self, v: &str) -> Self {
        self.until = Some(v.into());
        self
    }
}

/// `a` is a release older than `b`. Snapshots count as newest: that is what people run them for.
pub fn older(a: &str, b: &str) -> bool {
    let main = a.split(['-', ' ']).next().unwrap_or(a);
    let dotted = main.contains('.') && main.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    dotted && compare_dotted(main, b).is_lt()
}

fn prop(key: &str, category: PropertyCategory, kind: PropertyKind, default: &str, name: Text, about: Text) -> Property {
    Property { key: key.into(), name, about, category, kind, default: default.into(), advanced: false, since: None, until: None }
}

fn number(min: i64, max: i64) -> PropertyKind {
    PropertyKind::Number { min, max }
}

fn choice(options: Vec<(&str, Text)>) -> PropertyKind {
    PropertyKind::Choice { options: options.into_iter().map(|(v, label)| PropertyOption { value: v.into(), label }).collect() }
}

const LINE: PropertyKind = PropertyKind::Text { multiline: false };

/// Settings of remote access, managed by the launcher and never shown.
pub fn is_secret(key: &str) -> bool {
    key.contains("password") || key.contains("secret")
}

pub fn was_numbered(key: &str) -> bool {
    matches!(key, "difficulty" | "gamemode")
}

pub fn is_known(key: &str) -> bool {
    all("26.4").iter().chain(&all("1.8")).any(|p| p.key == key)
}

pub fn for_version(mc: &str) -> Vec<Property> {
    all(mc)
        .into_iter()
        .filter(|p| !p.since.as_deref().is_some_and(|v| older(mc, v)))
        .filter(|p| p.until.as_deref().is_none_or(|v| older(mc, v)))
        .collect()
}

fn all(mc: &str) -> Vec<Property> {
    use PropertyCategory::*;
    use PropertyKind::Toggle;
    let old_types = older(mc, "1.19");
    let level_type = |new, old| if old_types { old } else { new };
    vec![
        prop("motd", Basics, PropertyKind::Text { multiline: true }, "A Minecraft Server",
            text!("hosting.prop.motd.name", "Description"),
            text!("hosting.prop.motd.about", "The text under the name in the server list. Up to two lines.")),
        prop("max-players", Basics, number(1, 10_000), "20",
            text!("hosting.prop.maxPlayers.name", "Player limit"),
            text!("hosting.prop.maxPlayers.about", "How many people can play at the same time.")),
        prop("white-list", Basics, Toggle, "false",
            text!("hosting.prop.whiteList.name", "Only invited players"),
            text!("hosting.prop.whiteList.about", "Nobody can join except the players on your guest list.")),
        prop("enforce-whitelist", Basics, Toggle, "false",
            text!("hosting.prop.enforceWhitelist.name", "Remove uninvited players at once"),
            text!("hosting.prop.enforceWhitelist.about", "Players who are taken off the guest list have to leave right away.")).since("1.13").advanced(),
        prop("online-mode", Basics, Toggle, "true",
            text!("hosting.prop.onlineMode.name", "Check accounts"),
            text!("hosting.prop.onlineMode.about", "Asks Mojang whether each player is who they say they are. Without it, anyone can join under any name, yours included.")),
        prop("enable-status", Basics, Toggle, "true",
            text!("hosting.prop.enableStatus.name", "Show in the server list"),
            text!("hosting.prop.enableStatus.about", "When off, the server looks offline to everyone, but players can still join.")).since("1.16").advanced(),
        prop("hide-online-players", Basics, Toggle, "false",
            text!("hosting.prop.hidePlayers.name", "Hide who is playing"),
            text!("hosting.prop.hidePlayers.about", "The server list shows how many people play, but not their names.")).since("1.18").advanced(),
        prop("status-contact-details", Basics, LINE, "",
            text!("hosting.prop.contact.name", "Contact"),
            text!("hosting.prop.contact.about", "How to reach you. Everyone who sees the server can read it.")).since("26.4").advanced(),

        prop("gamemode", Gameplay, choice(vec![
                ("survival", text!("hosting.choice.survival", "Survival")),
                ("creative", text!("hosting.choice.creative", "Creative")),
                ("adventure", text!("hosting.choice.adventure", "Adventure")),
                ("spectator", text!("hosting.choice.spectator", "Spectator")),
            ]), "survival",
            text!("hosting.prop.gamemode.name", "Game mode"),
            text!("hosting.prop.gamemode.about", "The mode new players start in.")),
        prop("force-gamemode", Gameplay, Toggle, "false",
            text!("hosting.prop.forceGamemode.name", "Reset the game mode on joining"),
            text!("hosting.prop.forceGamemode.about", "Players get the mode above every time they join, whatever they had before.")).advanced(),
        prop("difficulty", Gameplay, choice(vec![
                ("peaceful", text!("hosting.choice.peaceful", "Peaceful")),
                ("easy", text!("hosting.choice.easy", "Easy")),
                ("normal", text!("hosting.choice.normal", "Normal")),
                ("hard", text!("hosting.choice.hard", "Hard")),
            ]), "easy",
            text!("hosting.prop.difficulty.name", "Difficulty"),
            text!("hosting.prop.difficulty.about", "How dangerous monsters and hunger are.")),
        prop("hardcore", Gameplay, Toggle, "false",
            text!("hosting.prop.hardcore.name", "Hardcore"),
            text!("hosting.prop.hardcore.about", "Players who die can only watch from then on.")),
        prop("pvp", Gameplay, Toggle, "true",
            text!("hosting.prop.pvp.name", "Players can fight each other"),
            text!("hosting.prop.pvp.about", "When off, players cannot hurt other players.")).until("1.21.9"),
        prop("allow-flight", Gameplay, Toggle, "false",
            text!("hosting.prop.allowFlight.name", "Allow flying"),
            text!("hosting.prop.allowFlight.about", "Does not remove survival players who seem to fly. Turn it on when a mod or a plugin lets them.")),
        prop("spawn-protection", Gameplay, number(0, 1000), "16",
            text!("hosting.prop.spawnProtection.name", "Protected area at the start"),
            text!("hosting.prop.spawnProtection.about", "Blocks around the spawn point that only operators can change. It has no effect while there are no operators. 0 turns it off.")),
        prop("player-idle-timeout", Gameplay, number(0, 100_000), "0",
            text!("hosting.prop.idleTimeout.name", "Remove idle players"),
            text!("hosting.prop.idleTimeout.about", "Minutes without moving before a player has to leave. 0 never removes anybody.")),
        prop("enable-command-block", Gameplay, Toggle, "false",
            text!("hosting.prop.commandBlocks.name", "Command blocks"),
            text!("hosting.prop.commandBlocks.about", "Many adventure maps need them.")).until("1.21.9"),
        prop("spawn-monsters", Gameplay, Toggle, "true",
            text!("hosting.prop.spawnMonsters.name", "Monsters"),
            text!("hosting.prop.spawnMonsters.about", "When off, no monsters appear at night or in the dark.")).until("1.21.9"),
        prop("spawn-animals", Gameplay, Toggle, "true",
            text!("hosting.prop.spawnAnimals.name", "Animals"),
            text!("hosting.prop.spawnAnimals.about", "When off, no animals appear.")).until("1.21.2").advanced(),
        prop("spawn-npcs", Gameplay, Toggle, "true",
            text!("hosting.prop.spawnNpcs.name", "Villagers"),
            text!("hosting.prop.spawnNpcs.about", "When off, no villagers appear.")).until("1.21.2").advanced(),
        prop("op-permission-level", Gameplay, number(1, 4), "4",
            text!("hosting.prop.opLevel.name", "Power of operators"),
            text!("hosting.prop.opLevel.about", "1 may build at the start, 2 may use cheats, 3 may remove players, 4 may do everything, stopping the server included.")).advanced(),

        prop("level-name", World, LINE, "world",
            text!("hosting.prop.levelName.name", "World folder"),
            text!("hosting.prop.levelName.about", "A name without a folder creates a new world on the next start. The old one stays where it is.")),
        prop("level-seed", World, LINE, "",
            text!("hosting.prop.levelSeed.name", "Seed"),
            text!("hosting.prop.levelSeed.about", "Decides how a new world looks. It has no effect on a world that exists.")),
        prop("level-type", World, choice(vec![
                (level_type("minecraft:normal", "default"), text!("hosting.choice.worldNormal", "Normal")),
                (level_type("minecraft:flat", "flat"), text!("hosting.choice.worldFlat", "Flat")),
                (level_type("minecraft:large_biomes", "largeBiomes"), text!("hosting.choice.worldLarge", "Large biomes")),
                (level_type("minecraft:amplified", "amplified"), text!("hosting.choice.worldAmplified", "Amplified")),
            ]), level_type("minecraft:normal", "default"),
            text!("hosting.prop.levelType.name", "World type"),
            text!("hosting.prop.levelType.about", "The shape of a new world. It has no effect on a world that exists.")),
        prop("generate-structures", World, Toggle, "true",
            text!("hosting.prop.structures.name", "Structures"),
            text!("hosting.prop.structures.about", "Villages, temples and other buildings in new parts of the world.")),
        prop("allow-nether", World, Toggle, "true",
            text!("hosting.prop.allowNether.name", "The Nether"),
            text!("hosting.prop.allowNether.about", "Whether portals to the Nether work.")).until("1.21.9"),
        prop("max-world-size", World, number(1, 29_999_984), "29999984",
            text!("hosting.prop.worldSize.name", "World border"),
            text!("hosting.prop.worldSize.about", "Distance in blocks from the centre to the furthest possible border.")).since("1.8").advanced(),

        prop("view-distance", Performance, number(3, 32), "10",
            text!("hosting.prop.viewDistance.name", "View distance"),
            text!("hosting.prop.viewDistance.about", "Chunks that players see around them. Lower it first when the server lags or the connection is slow.")),
        prop("simulation-distance", Performance, number(3, 32), "10",
            text!("hosting.prop.simulationDistance.name", "Simulation distance"),
            text!("hosting.prop.simulationDistance.about", "Chunks around each player in which animals move and plants grow. This costs the most processor time.")).since("1.18"),
        prop("entity-broadcast-range-percentage", Performance, number(10, 1000), "100",
            text!("hosting.prop.entityRange.name", "Distance at which creatures are visible"),
            text!("hosting.prop.entityRange.about", "In percent of the normal distance.")).since("1.16").advanced(),
        prop("pause-when-empty-seconds", Performance, number(-1, 86_400), "60",
            text!("hosting.prop.pauseEmpty.name", "Pause when nobody plays"),
            text!("hosting.prop.pauseEmpty.about", "Seconds without players until time stands still and the computer can rest. 0 never pauses.")).since("1.21.2"),
        prop("max-tick-time", Performance, number(-1, 9_223_372_036_854_775_807), "60000",
            text!("hosting.prop.maxTick.name", "Emergency stop"),
            text!("hosting.prop.maxTick.about", "Milliseconds the server may hang before it ends itself. -1 lets it try for as long as it takes, which slow computers and large mod packs need.")).since("1.8").advanced(),
        prop("sync-chunk-writes", Performance, Toggle, "true",
            text!("hosting.prop.syncWrites.name", "Write chunks at once"),
            text!("hosting.prop.syncWrites.about", "Safer when the power fails, but slower on hard disks.")).since("1.16").advanced(),
        prop("network-compression-threshold", Performance, number(-1, 1_000_000), "256",
            text!("hosting.prop.compression.name", "Compress messages from"),
            text!("hosting.prop.compression.about", "Size in bytes. Lower values save bandwidth and cost processor time. -1 never compresses.")).since("1.8").advanced(),

        prop("server-port", Network, number(1, 65_535), "25565",
            text!("hosting.prop.port.name", "Port"),
            text!("hosting.prop.port.about", "The number after the address. With 25565 players do not have to type it.")),
        prop("server-ip", Network, LINE, "",
            text!("hosting.prop.ip.name", "Only listen on this address"),
            text!("hosting.prop.ip.about", "Leave it empty. A wrong address keeps the server from starting.")).advanced(),
        prop("prevent-proxy-connections", Network, Toggle, "false",
            text!("hosting.prop.noProxies.name", "Block some VPN connections"),
            text!("hosting.prop.noProxies.about", "Refuses players whose login came from a different address than their connection. It can also stop players behind a tunnel.")).advanced(),
        prop("enforce-secure-profile", Network, Toggle, "true",
            text!("hosting.prop.secureProfile.name", "Require signed chat"),
            text!("hosting.prop.secureProfile.about", "Only players with a chat signature from Mojang can join.")).since("1.19").advanced(),
        prop("rate-limit", Network, number(0, 1_000_000), "0",
            text!("hosting.prop.rateLimit.name", "Message limit"),
            text!("hosting.prop.rateLimit.about", "Messages per second before a player is removed. 0 for no limit.")).since("1.16.2").advanced(),
        prop("accepts-transfers", Network, Toggle, "false",
            text!("hosting.prop.transfers.name", "Accept players sent by other servers"),
            text!("hosting.prop.transfers.about", "Lets other servers hand players over to this one.")).since("1.20.5").advanced(),
        prop("log-ips", Network, Toggle, "true",
            text!("hosting.prop.logIps.name", "Write down addresses"),
            text!("hosting.prop.logIps.about", "Puts the network address of each player into the log.")).since("1.20.2").advanced(),

        prop("resource-pack", ResourcePack, LINE, "",
            text!("hosting.prop.pack.name", "Resource pack"),
            text!("hosting.prop.pack.about", "Link to a zip file that players are offered when they join.")),
        prop("resource-pack-sha1", ResourcePack, LINE, "",
            text!("hosting.prop.packSha1.name", "Checksum of the pack"),
            text!("hosting.prop.packSha1.about", "SHA-1 of the zip file. With it, players download the pack again when it changes.")),
        prop("require-resource-pack", ResourcePack, Toggle, "false",
            text!("hosting.prop.packRequired.name", "The pack is required"),
            text!("hosting.prop.packRequired.about", "Players who refuse the pack cannot join.")).since("1.17"),
    ]
}
