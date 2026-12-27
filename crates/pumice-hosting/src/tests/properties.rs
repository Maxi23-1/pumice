use crate::properties::*;
use crate::schema;
use pumice_base::prelude::*;
use std::collections::BTreeMap;

const FILE: &str = "#Minecraft server properties\n#Sun Dec 27 05:00:00 CET 2026\nmotd=\\u00A7aHi\\: you \\uD83D\\uDE00\nserver-port=25565\nmy.plugin\\ key = some value \n\n! odd comment\ndifficulty=easy\nlong=a\\\n   b\n";

fn changes(v: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    v.iter().map(|(k, v)| (k.to_string(), v.map(String::from))).collect()
}

#[test]
fn round_trip_keeps_everything() {
    let mut p = Properties::parse(FILE);
    assert_eq!(p.text(), FILE);
    assert_eq!(p.get("motd"), Some("§aHi: you 😀"));
    assert_eq!(p.get("my.plugin key"), Some("some value "));
    assert_eq!(p.get("long"), Some("ab"));
    p.set("server-port", "25565");
    assert_eq!(p.text(), FILE, "an equal value changes nothing");

    p.set("server-port", "25570");
    p.set("motd", " =ñ\n2#");
    p.set("new", "C:\\x");
    p.remove("difficulty");
    let text = p.text();
    assert!(text.starts_with("#Minecraft server properties\n#Sun Dec 27"));
    assert!(text.contains("\nserver-port=25570\nmy.plugin\\ key = some value \n\n! odd comment\nlong=a\\\n   b\n"));
    assert!(text.is_ascii());
    let again = Properties::parse(&text);
    assert_eq!(again.get("motd"), Some(" =ñ\n2#"));
    assert_eq!(again.get("new"), Some("C:\\x"));
}

#[test]
fn form_follows_the_version() {
    let p = Properties::parse("difficulty=2\nrcon.password=x\nfoo=1\npvp=false\n");
    let v = view(&p, "1.8.8", false);
    let get = |k: &str| v.items.iter().find(|i| i.property.key == k);
    assert_eq!(get("difficulty").unwrap().value, "normal");
    assert!(get("pvp").unwrap().changed && get("simulation-distance").is_none());
    assert_eq!(v.other.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["foo"], "the password stays hidden");
    let new = view(&p, "26.3", false);
    assert!(new.items.iter().any(|i| i.property.key == "simulation-distance"));
    assert!(!new.items.iter().any(|i| i.property.key == "pvp"));
    assert!(view(&p, "26w51a", false).items.iter().any(|i| i.property.key == "status-contact-details"), "snapshots are new");
}

#[test]
fn changes_are_checked() {
    let mut p = Properties::parse("gamemode=0\n");
    apply(&mut p, "1.12.2", &changes(&[("gamemode", Some("creative")), ("custom", Some("x"))])).unwrap();
    assert_eq!((p.get("gamemode"), p.get("custom")), (Some("1"), Some("x")));
    apply(&mut p, "1.21", &changes(&[("gamemode", Some("creative")), ("custom", None)])).unwrap();
    assert_eq!((p.get("gamemode"), p.get("custom")), (Some("creative"), None));
    for (k, v) in [("gamemode", "god"), ("view-distance", "1000"), ("view-distance", "x"), ("hardcore", "yes"), ("a\nb", "x")] {
        assert_eq!(apply(&mut p, "1.21", &changes(&[(k, Some(v))])).unwrap_err().code, ErrorCode::InvalidInput, "{k}={v}");
    }
}

#[test]
fn defaults_are_valid() {
    for mc in ["1.8.8", "1.16.5", "1.21.4", "26.4.1"] {
        let list = schema::for_version(mc);
        assert!(list.len() > 20);
        for p in &list {
            p.check(&p.default).unwrap();
            assert_eq!(list.iter().filter(|q| q.key == p.key).count(), 1, "{}", p.key);
        }
    }
}
