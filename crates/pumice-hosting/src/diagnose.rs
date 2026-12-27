//! Why a server did not start, in plain words, with a way out.

use crate::model::{Extends, Failure, FailureCode, Server};
use crate::{flags, ports};
use pumice_base::content::ContentEntry;
use pumice_base::events::NoticeAction;
use pumice_base::instance::JavaChoice;
use pumice_base::prelude::*;
use pumice_game::tuning::hardware::Hardware;

/// Text in the log and what it means. The first match in this order wins, whatever the order in
/// the log: one problem usually drags others behind it.
const SIGNS: &[(FailureCode, &[&str])] = &[
    (FailureCode::Eula, &["You need to agree to the EULA"]),
    (
        FailureCode::MemoryUnavailable,
        &[
            "Could not reserve enough space",
            "insufficient memory for the Java Runtime Environment",
            "Initial heap size set to a larger value than the maximum",
            "Too small maximum heap",
            "Invalid maximum heap size",
            "Native memory allocation",
        ],
    ),
    (
        FailureCode::WrongJava,
        &[
            "UnsupportedClassVersionError",
            "Unsupported Java detected",
            "requires running the server with Java",
            "has been compiled by a more recent version of the Java",
            "cannot be cast to class java.net.URLClassLoader",
            "requires Java ",
            "Unsupported class file major version",
        ],
    ),
    (
        FailureCode::DamagedFiles,
        &["Unable to access jarfile", "Invalid or corrupt jarfile", "zip END header not found", "Could not find or load main class"],
    ),
    (FailureCode::PortInUse, &["FAILED TO BIND TO PORT", "Address already in use", "Failed to bind to port"]),
    (
        FailureCode::WorldInUse,
        &[
            "already locked (possibly by other Minecraft instance",
            "DirectoryLock$LockException",
            "is being accessed from another location",
            "Failed to check session lock",
        ],
    ),
    (
        FailureCode::WorldTooNew,
        &[
            "created by a newer version of",
            "saved with newer version of minecraft",
            "saved in a newer version",
            "Loading a newer version is not supported",
        ],
    ),
    (
        FailureCode::ClientOnlyMod,
        &["for invalid dist DEDICATED_SERVER", "in environment type SERVER", "NoClassDefFoundError: net/minecraft/client/"],
    ),
    (
        FailureCode::MissingDependency,
        &[
            "Missing or unsupported mandatory dependencies",
            ", which is missing!",
            "Unknown/missing dependency plugins",
            "UnknownDependencyException",
            "requires mod ",
        ],
    ),
    (
        FailureCode::IncompatibleContent,
        &[
            "Incompatible mods found",
            "Some of your mods are incompatible",
            "Mod resolution failed",
            "Mod loading has failed",
            "MixinApplyError",
            "Mixin apply failed",
        ],
    ),
    (FailureCode::OutOfMemory, &["java.lang.OutOfMemoryError"]),
    (FailureCode::WorldDamaged, &["Failed to load level data", "Exception reading", "Failed to load world data"]),
    (FailureCode::Hung, &["Considering it to be crashed", "The server has stopped responding"]),
];

/// Watches the log while the server runs. Keeps only the few lines that matter.
#[derive(Debug, Clone, Default)]
pub struct Detector {
    found: Option<(usize, String)>,
    /// Lines that may name the guilty file.
    context: Vec<String>,
    report: Option<String>,
}

impl Detector {
    pub fn feed(&mut self, msg: &str) {
        if let Some((_, path)) = msg.split_once("crash report has been saved to: ")
            && let Some(at) = path.find("crash-reports")
        {
            self.report = Some(path[at..].trim().replace('\\', "/"));
        }
        let end = self.found.as_ref().map_or(SIGNS.len(), |(i, _)| *i);
        if let Some(i) = SIGNS[..end].iter().position(|(_, signs)| signs.iter().any(|s| msg.contains(s))) {
            self.found = Some((i, clip(msg)));
        }
        if self.found.is_some() && self.context.len() < 40 {
            self.context.push(clip(msg));
        }
    }

    pub fn code(&self) -> FailureCode {
        self.found.as_ref().map_or(FailureCode::Unknown, |(i, _)| SIGNS[*i].0)
    }

    /// Nothing seen that ends a server.
    pub fn failure_free(&self) -> bool {
        self.report.is_none() && !matches!(self.code(), FailureCode::Hung | FailureCode::OutOfMemory)
    }

    pub fn failure(&self, s: &Server, hw: &Hardware) -> Failure {
        let line = self.found.as_ref().map(|(_, l)| l.as_str());
        let mut f = explain(self.code(), s, hw, line, &self.context);
        f.report = self.report.clone();
        f
    }
}

fn clip(s: &str) -> String {
    s.chars().take(500).collect()
}

/// Problems that come back on every start, so starting again helps nobody.
pub fn is_permanent(code: FailureCode) -> bool {
    !matches!(code, FailureCode::Unknown | FailureCode::OutOfMemory | FailureCode::Hung)
}

fn action(label: Text, method: &str, params: Value) -> Option<NoticeAction> {
    Some(NoticeAction { label, method: method.into(), params })
}

/// Java version named in a message, directly or as the number of a class file.
fn wanted_java(line: &str) -> Option<u32> {
    let number = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u32>().ok();
    if let Some((_, r)) = line.split_once("(class file version ") {
        return number(r).map(|v| v.saturating_sub(44));
    }
    if let Some((_, r)) = line.split_once("Only up to Java ") {
        return number(r);
    }
    line.match_indices("Java ").find_map(|(i, _)| number(&line[i + 5..])).filter(|v| (8..100).contains(v))
}

/// The installed file a message talks about: by file name, id or name.
fn culprit<'a>(s: &'a Server, lines: &[String]) -> Option<&'a ContentEntry> {
    let quoted = |l: &str, w: &str| {
        !w.is_empty()
            && l.match_indices(w).any(|(i, _)| {
                let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
                edge(l[..i].chars().next_back()) && edge(l[i + w.len()..].chars().next())
            })
    };
    s.content.iter().filter(|e| e.enabled).find(|e| {
        let file = e.path.rsplit('/').next().unwrap_or(&e.path);
        lines.iter().any(|l| {
            l.contains(file) || e.mod_ids.iter().any(|id| id.len() > 3 && quoted(l, id)) || (e.name.len() > 3 && quoted(l, &e.name))
        })
    })
}

fn explain(code: FailureCode, s: &Server, hw: &Hardware, line: Option<&str>, context: &[String]) -> Failure {
    let id = &s.id;
    let mods = s.software.extends() == Extends::Mods;
    let switch_off = |e: &ContentEntry| {
        action(
            text!("hosting.fix.disable", "Switch off {name}", name = e.name),
            "hosting.content.toggle",
            json!({ "server": id, "paths": [e.path], "enabled": false }),
        )
    };
    let (reason, advice, fix) = match code {
        FailureCode::Eula => (
            text!("hosting.fail.eula", "Mojang's licence for servers was not accepted."),
            Some(text!("hosting.fail.eula.advice", "Read it at minecraft.net/eula and accept it to go on.")),
            action(text!("hosting.fix.eula", "I accept the licence"), "hosting.acceptEula", json!({ "server": id, "accept": true })),
        ),
        FailureCode::PortInUse => {
            let who = ports::owner(s.port);
            let reason = match &who {
                Some((_, name)) => text!("hosting.fail.port.by", "Port {port} is already used by {name}.", port = s.port, name = name),
                None => text!("hosting.fail.port", "Port {port} is already used by another program.", port = s.port),
            };
            let fix = ports::pick(&[s.port], ports::is_free).ok().and_then(|p| {
                action(text!("hosting.fix.port", "Use port {port}", port = p), "hosting.update", json!({ "server": id, "port": p }))
            });
            (
                reason,
                Some(text!(
                    "hosting.fail.port.advice",
                    "Often it is another Minecraft server that is still running. Stop it, or use another port."
                )),
                fix,
            )
        }
        FailureCode::WrongJava => {
            let wanted = line.and_then(wanted_java).unwrap_or(s.java_major);
            let fix = if s.java != JavaChoice::Auto || wanted != s.java_major {
                action(
                    text!("hosting.fix.java", "Use Java {major}", major = wanted),
                    "hosting.update",
                    json!({ "server": id, "java": { "mode": "auto" }, "javaMajor": wanted }),
                )
            } else {
                None
            };
            (
                text!("hosting.fail.java", "The server needs another version of Java."),
                Some(text!("hosting.fail.java.advice", "Let Pumice choose Java. It downloads the right one when it is missing.")),
                fix,
            )
        }
        FailureCode::MemoryUnavailable => {
            let less = (s.memory_mb / 2).max(1024).min(s.memory_mb);
            let fix = (less < s.memory_mb)
                .then(|| {
                    action(
                        text!("hosting.fix.lessMemory", "Give it {mb} MB", mb = less),
                        "hosting.update",
                        json!({ "server": id, "memoryMb": less }),
                    )
                })
                .flatten();
            (
                text!("hosting.fail.memoryUnavailable", "The computer could not give the server {mb} MB of memory.", mb = s.memory_mb),
                Some(text!("hosting.fail.memoryUnavailable.advice", "Close other programs, or give the server less memory.")),
                fix,
            )
        }
        FailureCode::OutOfMemory => {
            let more = (s.memory_mb / 2 * 3 / 256 * 256).min(flags::max_mb(hw) / 256 * 256);
            let fix = (more > s.memory_mb)
                .then(|| {
                    action(
                        text!("hosting.fix.moreMemory", "Give it {mb} MB", mb = more),
                        "hosting.update",
                        json!({ "server": id, "memoryMb": more }),
                    )
                })
                .flatten();
            (
                text!("hosting.fail.outOfMemory", "The server used up its {mb} MB of memory.", mb = s.memory_mb),
                Some(text!(
                    "hosting.fail.outOfMemory.advice",
                    "Give it more memory, lower the view distance, or remove some mods or plugins."
                )),
                fix,
            )
        }
        FailureCode::MissingDependency => (
            if mods {
                text!("hosting.fail.dependency.mod", "A mod needs another mod that is missing.")
            } else {
                text!("hosting.fail.dependency.plugin", "A plugin needs another plugin that is missing.")
            },
            Some(text!("hosting.fail.dependency.advice", "Install what is missing. The log names it.")),
            culprit(s, context).and_then(switch_off),
        ),
        FailureCode::ClientOnlyMod => (
            text!("hosting.fail.clientMod", "One of the mods only works in the game, not on a server."),
            Some(text!("hosting.fail.clientMod.advice", "Switch it off here. Players can keep it.")),
            culprit(s, context).and_then(switch_off),
        ),
        FailureCode::IncompatibleContent => (
            text!("hosting.fail.incompatible", "Some mods do not work together or with this version."),
            Some(text!("hosting.fail.incompatible.advice", "The log says which ones. Update them or switch them off.")),
            culprit(s, context).and_then(switch_off),
        ),
        FailureCode::WorldTooNew => (
            text!("hosting.fail.worldNewer", "The world was saved with a newer version than Minecraft {version}.", version = s.mc_version),
            Some(text!("hosting.fail.worldNewer.advice", "Worlds cannot go back. Update the server, or restore a backup from before.")),
            None,
        ),
        FailureCode::WorldInUse => (
            text!("hosting.fail.worldInUse", "The world is open in another program."),
            Some(text!("hosting.fail.worldInUse.advice", "Leave the world in the game, or stop the other server, and try again.")),
            None,
        ),
        FailureCode::WorldDamaged => (
            text!("hosting.fail.worldDamaged", "The world could not be read."),
            Some(text!("hosting.fail.worldDamaged.advice", "Restore a backup of the server.")),
            None,
        ),
        FailureCode::DamagedFiles => (
            text!("hosting.fail.files", "Files of the server are missing or damaged."),
            Some(text!("hosting.fail.files.advice", "Install them again. The world, the settings and the plugins stay.")),
            action(text!("hosting.fix.reinstall", "Repair"), "hosting.changeVersion", json!({ "server": id })),
        ),
        FailureCode::Hung => (
            text!("hosting.fail.hung", "The server hung for a minute and ended itself."),
            Some(text!(
                "hosting.fail.hung.advice",
                "This computer may be too slow for so many players, mods or chunks. Without the time limit the server waits instead."
            )),
            action(
                text!("hosting.fix.hung", "Remove the time limit"),
                "hosting.setProperties",
                json!({ "server": id, "values": { "max-tick-time": "-1" } }),
            ),
        ),
        FailureCode::Unknown => (
            text!("hosting.fail.unknown", "The server stopped unexpectedly."),
            Some(text!("hosting.fail.unknown.advice", "The last lines of the log usually say why.")),
            None,
        ),
    };
    Failure { code, reason, advice, fix, line: line.map(str::to_string), report: None }
}

/// The failure as an error, for tasks and commands.
pub fn as_error(f: &Failure) -> Error {
    let mut e = Error::external(f.reason.en.clone()).key(f.reason.key.clone()).details(json!({ "failure": f }));
    if let Some(a) = &f.advice {
        e = e.hint(a.en.clone());
    }
    e
}

/// A failure found before Java is even started.
pub fn early(code: FailureCode, s: &Server) -> Failure {
    explain(code, s, &Hardware::read(false), None, &[])
}
