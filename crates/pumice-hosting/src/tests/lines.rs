use crate::diagnose::Detector;
use crate::logline::{Parsed, Signal, is_measurement, parse, plain, signal};
use crate::model::{FailureCode, Software};
use crate::{complete, flags, tests};
use pumice_base::events::LogLevel::{self, *};
use pumice_game::tuning::hardware::Hardware;

fn p(line: &str) -> (LogLevel, Option<String>, String) {
    let Parsed { level, src, msg, .. } = parse(line, Info);
    (level, src, msg)
}

fn s(line: &str) -> Option<Signal> {
    signal(&parse(&plain(line), Info))
}

#[test]
fn headers_of_every_software() {
    let main = || Some("Server thread".to_string());
    assert_eq!(p("[12:34:56] [Server thread/INFO]: Preparing spawn area: 0%"), (Info, main(), "Preparing spawn area: 0%".into()));
    assert_eq!(p("[12:34:56 WARN]: [Essentials] Old config"), (Warn, None, "[Essentials] Old config".into()));
    assert_eq!(
        p("[27Dec2026 12:34:56.123] [Server thread/ERROR] [net.minecraft.server.MinecraftServer/]: Bad"),
        (Error, Some("MinecraftServer".into()), "Bad".into())
    );
    assert_eq!(
        p("[12:34:56] [Server thread/INFO] [minecraft/DedicatedServer]: Done"),
        (Info, Some("DedicatedServer".into()), "Done".into())
    );
    assert_eq!(p("2013-07-01 12:00:01 [SEVERE] Oh no"), (Error, None, "Oh no".into()));
    assert_eq!(p("Starting net.minecraft.server.Main"), (Info, None, "Starting net.minecraft.server.Main".into()));
    assert_eq!(p("Error: Unable to access jarfile server.jar").0, Error);
    assert_eq!(parse("\tat java.base/Foo.bar(Foo.java:1)", Error).level, Error, "a stack trace belongs to the line before");
    assert_eq!(p("[Not a header] text").2, "[Not a header] text");
    for odd in ["", "[", "[12:00", "[12:00:00]", "[12:00:00] [x]: y", "[12:00:00 INFO]", "2013-07-01 12:00:01 [ñ", "ñññññññññññññññ"]
    {
        p(odd);
    }
}

#[test]
fn colours_are_removed() {
    assert_eq!(plain("\u{1b}[32;1mgreen\u{1b}[m §cred\r"), "green red");
    assert_eq!(plain("\u{1b}[38;2;255;170;0mx\u{1b}[K"), "x");
}

#[test]
fn players_come_and_go() {
    let joined = |n: &str| Some(Signal::Joined(n.into()));
    let left = |n: &str| Some(Signal::Left(n.into()));
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Steve joined the game"), joined("Steve"));
    assert_eq!(s("[12:00:00 INFO]: Alex_1 (formerly known as Bob) joined the game"), joined("Alex_1"));
    assert_eq!(s("[12:00:00 INFO]: .Bedrock_Kid joined the game"), joined(".Bedrock_Kid"));
    assert_eq!(s("[12:00:00 INFO]: Steve[/127.0.0.1:50000] logged in with entity id 12 at ([world]1.0, 2.0, 3.0)"), joined("Steve"));
    assert_eq!(s("[12:00:00] [Server thread/INFO] [minecraft/MinecraftServer]: Steve left the game"), left("Steve"));
    assert_eq!(s("[12:00:00 INFO]: Steve lost connection: Disconnected"), left("Steve"));
    assert_eq!(s("[12:00:00 INFO]: Steve (/1.2.3.4:5) lost connection: Timed out"), left("Steve"));
    assert_eq!(
        s("[12:00:00] [User Authenticator #1/INFO]: UUID of player Steve is 069a79f4-44e9-4726-a5be-fca90e38aaf5"),
        Some(Signal::Uuid { name: "Steve".into(), uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into() })
    );
    // Nobody can fake it in the chat.
    for fake in [
        "<Eve> Bob joined the game",
        "[Not Secure] <Eve> Bob joined the game",
        "[Eve] Bob joined the game",
        "* Eve Bob joined the game",
        "/x lost connection: y",
    ] {
        assert_eq!(s(&format!("[12:00:00] [Server thread/INFO]: {fake}")), None, "{fake}");
    }
    assert_eq!(s("Bob joined the game"), None, "printed without a header by a plugin");
}

#[test]
fn milestones_and_ticks() {
    assert_eq!(s("[12:00:00 INFO]: Done (3.204s)! For help, type \"help\""), Some(Signal::Ready { seconds: 3.204 }));
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Done (12,5s)! For help, type \"help\" or \"?\""), Some(Signal::Ready { seconds: 12.5 }));
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Done (soon)"), None);
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Saved the game"), Some(Signal::Saved));
    // Recorded from Paper 26.3.
    assert_eq!(s("[06:17:59] [Server thread/INFO]: System chat: Saved the game"), Some(Signal::Saved));
    assert_eq!(s("[06:17:59] [Server thread/INFO]: System chat: Steve joined the game"), Some(Signal::Joined("Steve".into())));
    assert_eq!(s("[06:17:59] [Server thread/INFO]: System chat: <Eve> Steve joined the game"), None);
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Stopping the server"), Some(Signal::Stopping));
    assert_eq!(s("[12:00:00 INFO]: §6TPS from last 1m, 5m, 15m: §a*20.0, §a20.0, §a19.5"), Some(Signal::Tps(20.0)));
    assert_eq!(s("[12:00:00 INFO]: ◴ 1.5/0.3/2.0, 0.5/0.3/3.0, 0.4/0.2/9.9"), Some(Signal::Mspt(1.5)));
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Average time per tick: 2.4ms (Target: 50.0ms)"), Some(Signal::Mspt(2.4)));
    assert_eq!(s("Average time per tick: 0.1ms (Target: 50.0ms)"), Some(Signal::Mspt(0.1)), "recorded from 26.4.1");
    assert_eq!(s("Done (1.0s)! For help, type \"help\""), None);
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Overall: Mean tick time: 0.500 ms. Mean TPS: 19.900"), Some(Signal::Tps(19.9)));
    assert_eq!(s("[12:00:00] [Server thread/INFO]: Overall: 20.000 TPS (0.512 ms/tick)"), Some(Signal::Tps(20.0)));
    assert!(is_measurement("Target tick rate: 20.0 per second.") && !is_measurement("Steve joined the game"));
}

#[test]
fn failures_in_plain_words() {
    let (_d, ctx) = tests::app();
    let mut srv = tests::server(&ctx, "s", Software::Paper);
    let hw = Hardware { total_mb: 16000, available_mb: 8000, threads: 8, gpus: vec![] };
    let read = |srv: &crate::model::Server, lines: &[&str]| {
        let mut d = Detector::default();
        lines.iter().for_each(|l| d.feed(l));
        d.failure(srv, &hw)
    };
    let f = read(
        &srv,
        &[
            "java.lang.UnsupportedClassVersionError: x has been compiled by a more recent version of the Java Runtime (class file version 69.0), this version",
        ],
    );
    assert_eq!(f.code, FailureCode::WrongJava);
    assert_eq!(f.fix.unwrap().params["javaMajor"], 25);
    let f = read(&srv, &["Unsupported Java detected (65.0). Only up to Java 17 is supported."]);
    assert_eq!(f.fix.unwrap().params["javaMajor"], 17);

    let f = read(
        &srv,
        &[
            "Exception in thread \"Server thread\" java.lang.OutOfMemoryError: Java heap space",
            "This crash report has been saved to: C:\\x\\crash-reports\\crash-1.txt",
        ],
    );
    assert_eq!((f.code, f.report.as_deref()), (FailureCode::OutOfMemory, Some("crash-reports/crash-1.txt")));
    assert_eq!(f.fix.unwrap().params["memoryMb"], 1536);

    let f = read(&srv, &["The exception was: java.net.BindException: Address already in use: bind"]);
    assert_eq!((f.code, f.fix.unwrap().method.as_str()), (FailureCode::PortInUse, "hosting.update"));
    assert_eq!(read(&srv, &["You need to agree to the EULA in order to run the server."]).fix.unwrap().method, "hosting.acceptEula");
    assert_eq!(read(&srv, &["nothing special"]).code, FailureCode::Unknown);

    // The cause wins over what it leads to, in either order.
    let both = ["java.lang.OutOfMemoryError", "Could not reserve enough space for object heap"];
    assert_eq!(read(&srv, &both).code, FailureCode::MemoryUnavailable);
    assert_eq!(read(&srv, &[both[1], both[0]]).code, FailureCode::MemoryUnavailable);

    srv.software = Software::Fabric;
    let mut e = pumice_content::scan::entry_from("mods/fancy-hud.jar", pumice_base::content::ContentKind::Mod, None, None);
    e.mod_ids = vec!["fancyhud".into()];
    srv.content.push(e);
    let f = read(
        &srv,
        &[
            "java.lang.RuntimeException: Cannot load class net.minecraft.client.gui.Screen in environment type SERVER",
            "Could not execute entrypoint provided by 'fancyhud'",
        ],
    );
    assert_eq!(f.code, FailureCode::ClientOnlyMod);
    assert_eq!(f.fix.unwrap().params["paths"][0], "mods/fancy-hud.jar");
}

#[test]
fn command_suggestions() {
    let (_d, ctx) = tests::app();
    let srv = tests::server(&ctx, "s", Software::Paper);
    let who = ["Steve".to_string(), "Alex".to_string()];
    let c = |t: &str| complete::complete(&srv, &who, t);
    assert_eq!(c("/whit"), ["whitelist"]);
    assert_eq!(c("whitelist a"), ["add"]);
    assert_eq!(c("whitelist  add s"), ["Steve"]);
    assert_eq!(c("kick "), ["Alex", "Steve"]);
    assert!(c("tp").contains(&"tps".to_string()) && c("nonsense x").is_empty());
}

#[test]
fn memory_and_options() {
    let (_d, ctx) = tests::app();
    let mut srv = tests::server(&ctx, "s", Software::Paper);
    let hw = |total_mb, available_mb| Hardware { total_mb, available_mb, threads: 8, gpus: vec![] };
    let big = hw(32000, 24000);
    let a = flags::plan(&srv, &big).args;
    assert!(
        a.contains(&"-Xmx1024M".into())
            && a.contains(&"-Xms1024M".into())
            && a.contains(&"-XX:+UseG1GC".into())
            && a.contains(&"-XX:+AlwaysPreTouch".into())
    );
    // Little free memory: nothing is reserved in advance.
    srv.recommended_flags = vec!["-XX:+UseCompactObjectHeaders".into(), "-XX:+AlwaysPreTouch".into()];
    let tight = flags::plan(&srv, &hw(16000, 900));
    assert!(
        tight.args.contains(&"-Xms256M".into())
            && !tight.args.contains(&"-XX:+AlwaysPreTouch".into())
            && tight.args.contains(&"-XX:+UseCompactObjectHeaders".into())
    );
    assert_eq!(tight.warnings.len(), 1);
    srv.memory_mb = 60_000;
    assert_eq!(flags::plan(&srv, &hw(16000, 12000)).memory_mb, flags::max_mb(&hw(16000, 12000)));
    assert!(flags::check_memory(&hw(16000, 0), 60_000).is_err() && flags::check_memory(&hw(16000, 0), 100).is_err());
    for total in [4000, 8000, 16000, 64000] {
        let hw = hw(total, total / 2);
        for (s, mods) in [(Software::Paper, 0), (Software::Fabric, 300)] {
            flags::check_memory(&hw, flags::suggested_mb(&hw, s, mods)).unwrap();
        }
    }
}
