//! Suggestions while typing a command.

use crate::model::{PluginApi, Server};
use pumice_base::instance::LoaderKind;

const COMMON: &[&str] = &[
    "advancement",
    "ban",
    "ban-ip",
    "banlist",
    "clear",
    "clone",
    "defaultgamemode",
    "deop",
    "difficulty",
    "effect",
    "enchant",
    "execute",
    "experience",
    "fill",
    "forceload",
    "function",
    "gamemode",
    "gamerule",
    "give",
    "help",
    "kick",
    "kill",
    "list",
    "locate",
    "loot",
    "me",
    "msg",
    "op",
    "pardon",
    "pardon-ip",
    "particle",
    "playsound",
    "reload",
    "save-all",
    "save-off",
    "save-on",
    "say",
    "schedule",
    "scoreboard",
    "seed",
    "setblock",
    "setidletimeout",
    "setworldspawn",
    "spawnpoint",
    "spreadplayers",
    "stop",
    "stopsound",
    "summon",
    "tag",
    "team",
    "teammsg",
    "teleport",
    "tell",
    "tellraw",
    "tick",
    "time",
    "title",
    "tp",
    "transfer",
    "trigger",
    "weather",
    "whitelist",
    "worldborder",
    "xp",
];
const PLUGIN: &[&str] = &["plugins", "restart", "spigot", "timings", "version"];
const PAPER: &[&str] = &["mspt", "paper", "tps", "spark"];

/// First words after a command. `@` stands for a player.
const ARGUMENTS: &[(&str, &[&str])] = &[
    ("whitelist", &["add", "list", "off", "on", "reload", "remove"]),
    ("whitelist add", &["@"]),
    ("whitelist remove", &["@"]),
    ("gamemode", &["adventure", "creative", "spectator", "survival"]),
    ("gamemode creative", &["@"]),
    ("gamemode survival", &["@"]),
    ("gamemode adventure", &["@"]),
    ("gamemode spectator", &["@"]),
    ("defaultgamemode", &["adventure", "creative", "spectator", "survival"]),
    ("difficulty", &["easy", "hard", "normal", "peaceful"]),
    ("time", &["add", "query", "set"]),
    ("time set", &["day", "midnight", "night", "noon"]),
    ("weather", &["clear", "rain", "thunder"]),
    ("save-all", &["flush"]),
    ("banlist", &["ips", "players"]),
    ("tick", &["freeze", "query", "rate", "sprint", "step", "unfreeze"]),
    ("worldborder", &["add", "center", "damage", "get", "set", "warning"]),
    ("op", &["@"]),
    ("deop", &["@"]),
    ("kick", &["@"]),
    ("ban", &["@"]),
    ("tp", &["@"]),
    ("teleport", &["@"]),
    ("give", &["@"]),
    ("kill", &["@"]),
    ("clear", &["@"]),
    ("msg", &["@"]),
    ("tell", &["@"]),
];

/// Words that can stand at the end of `text`, in place of its last word.
pub fn complete(s: &Server, players: &[String], text: &str) -> Vec<String> {
    let text = text.trim_start().trim_start_matches('/');
    let (before, last) = text.rsplit_once(' ').unwrap_or(("", text));
    let before = before.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut words: Vec<String> = if before.is_empty() {
        let mut v: Vec<&str> = COMMON.to_vec();
        if s.software.plugin_api() == Some(PluginApi::Bukkit) {
            v.extend(PLUGIN);
            if s.software.is_paper() {
                v.extend(PAPER);
            }
        }
        match s.software.loader() {
            Some(LoaderKind::Forge) => v.push("forge"),
            Some(LoaderKind::Neoforge) => v.push("neoforge"),
            _ => {}
        }
        v.into_iter().map(String::from).collect()
    } else {
        let known = ARGUMENTS.iter().find(|(k, _)| k.eq_ignore_ascii_case(&before));
        known.into_iter().flat_map(|(_, w)| w.iter()).flat_map(|w| if *w == "@" { players.to_vec() } else { vec![w.to_string()] }).collect()
    };
    let last = last.to_lowercase();
    words.retain(|w| w.to_lowercase().starts_with(&last));
    words.sort_by_key(|w| w.to_lowercase());
    words.dedup();
    words
}
