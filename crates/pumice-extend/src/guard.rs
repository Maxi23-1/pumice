//! What a caller that is not the user may ask for: plugins, and AI assistants below full access.
//!
//! The permissions of the registry say which methods may be called. This looks at what is inside
//! the call. Many methods take a path, an address or a command and are meant for the person at the
//! computer. Without this, a plugin that may rename an instance could also make it run a program.

use crate::manifest::NetPattern;
use pumice_base::prelude::*;
use serde_json::Map;

/// Parameters that equal running code, reaching files outside an instance, or giving a consent
/// that belongs to the user, whatever method takes them. Every key that ends in `args` counts too.
const FORBIDDEN_KEYS: &[&str] = &[
    // Running code.
    "prelaunch",
    "postexit",
    "wrapper",
    "env",
    "javapath",
    "executable",
    // Where things are, and the settings of other modules.
    "dirs",
    "modules",
    // Consents.
    "accept",
    "accepteula",
    "acceptrisk",
    "allowhosts",
    "consent",
    "ownsgame",
    "permanent",
    "relay",
    "relaypassword",
];

/// Fields with free text, where a leading slash is a chat command and not a path.
const TEXT_KEYS: &[&str] = &[
    "command",
    "line",
    "text",
    "message",
    "motd",
    "notes",
    "query",
    "search",
    "css",
    "description",
    "name",
    "title",
    "lore",
    "value",
    "input",
];

const OUTSIDE: &str = "only the user may name files outside an instance";

/// Check the parameters of a call. `net` holds the addresses the caller may name.
pub fn check(method: &str, v: &Value, net: &[NetPattern]) -> std::result::Result<(), String> {
    // These always work on files of the computer, so even a relative path is out of bounds.
    let local = matches!(method, "themes.export" | "themes.addFile")
        || (method == "themes.import" && !v["source"].as_str().is_some_and(|s| s.starts_with("https://")));
    if local {
        return Err(OUTSIDE.into());
    }
    // Installing OptiFine from a file runs a program that is inside that file.
    if method == "game.optifine" && !v["path"].is_null() {
        return Err("only the user may choose the OptiFine file".into());
    }
    // In a merge patch `null` is a change: it puts a setting back to its default.
    walk("", v, net, method == "settings.update")
}

fn walk(key: &str, v: &Value, net: &[NetPattern], patch: bool) -> std::result::Result<(), String> {
    match v {
        Value::Object(o) => {
            // `java: {mode: "path"}` names a program to run.
            if key == "java" && o.get("mode").is_some_and(|m| m.as_str().is_none_or(|m| !m.eq_ignore_ascii_case("auto"))) {
                return Err("only the user may choose a Java by path".into());
            }
            o.iter().try_for_each(|(k, v)| {
                let low = k.replace('_', "").to_ascii_lowercase();
                let forbidden = FORBIDDEN_KEYS.contains(&low.as_str()) || low.ends_with("args");
                if forbidden && (patch || !is_empty(v)) {
                    return Err(format!("only the user may set \"{k}\""));
                }
                walk(&low, v, net, patch)
            })
        }
        Value::Array(a) => a.iter().try_for_each(|v| walk(key, v, net, patch)),
        Value::String(s) => text(key, s, net),
        _ => Ok(()),
    }
}

/// Values that leave things as they are.
fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => Map::is_empty(o),
        _ => false,
    }
}

fn text(key: &str, s: &str, net: &[NetPattern]) -> std::result::Result<(), String> {
    // Parsers of paths and addresses skip these too.
    let s = s.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
    let free_text = TEXT_KEYS.contains(&key);
    let starts = |p: &str| s.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p));
    if !free_text && (starts("http:") || starts("https:")) {
        let ok = url::Url::parse(s).is_ok_and(|u| net.iter().any(|p| p.matches(&u)));
        return if ok { Ok(()) } else { Err("addresses need a \"net\" permission that covers them".into()) };
    }
    let b = s.as_bytes();
    // On Windows `C:x` is relative to the current folder of that drive, and `\x` to its root.
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let absolute = if free_text {
        drive && matches!(b.get(2), Some(b'/' | b'\\')) || s.starts_with("\\\\") || s.starts_with("//") || starts("file:")
    } else {
        drive || s.starts_with(['/', '\\']) || starts("file:")
    };
    let climbs = !free_text && s.split(['/', '\\']).any(|p| p == "..");
    if absolute || climbs { Err(OUTSIDE.into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_parameters_are_refused() {
        let net = [NetPattern::parse("https://a.test/*").unwrap()];
        for bad in [
            json!({"id": "a", "overrides": {"jvmArgs": ["-javaagent:x"]}}),
            json!({"overrides": {"jvm_args": ["x"]}}),
            json!({"set": {"extraJvmArgs": ["-javaagent:mods/x.jar"]}}),
            json!({"variants": [{"patches": [{"type": "jvm", "args": ["-XX:OnOutOfMemoryError=x"]}]}]}),
            json!({"patch": {"game": {"preLaunch": "calc.exe"}}}),
            json!({"patch": {"game": {"wrapper": "x"}}}),
            json!({"patch": {"dirs": {"java": ["x"]}}}),
            json!({"java": {"mode": "path", "path": "C:\\evil\\java.exe"}}),
            json!({"java": {"mode": "path", "path": "java.exe"}}),
            json!({"path": "/etc/passwd"}),
            json!({"paths": ["ok.txt", "/etc/passwd"]}),
            json!({"path": "..\\..\\secret"}),
            json!({"path": "\\Users\\me\\key"}),
            json!({"path": "C:key"}),
            json!({"source": "\\\\server\\share"}),
            json!({"source": "FILE:///etc/passwd"}),
            json!({"text": "C:/Users/me/key"}),
            json!({"source": "https://evil.test/?stolen"}),
            json!({"look": {"icon": "HTTPS:evil.test/?stolen"}}),
            json!({"icon": " \thttps://evil.test/"}),
            json!({"acceptEula": true}),
            json!({"consent": true, "acceptRisk": true}),
            json!({"relay": "evil.example"}),
            json!({"allowHosts": ["evil.example"]}),
            json!({"id": "a", "permanent": true}),
        ] {
            assert!(check("x.y", &bad, &net).is_err(), "{bad}");
        }
        for ok in [
            json!({"id": "a", "name": "New name", "overrides": {"jvmArgs": null, "env": {}, "preLaunch": ""}}),
            json!({"command": "/say hi"}),
            json!({"path": "mods/a.jar", "url": "https://a.test/x"}),
            json!({"notes": "/spawn is the lobby"}),
            json!({"notes": "https://wiki.test/page"}),
            json!({"notes": "A: the base, B: the farm"}),
            json!({"java": {"mode": "auto"}, "acceptRisk": false}),
        ] {
            assert!(check("x.y", &ok, &net).is_ok(), "{ok}");
        }
        assert!(check("themes.export", &json!({"id": "a", "path": "x.json"}), &net).is_err());
        assert!(check("themes.import", &json!({"source": "x.json"}), &net).is_err());
        assert!(check("game.optifine", &json!({"instance": "a", "path": "mods/x.jar"}), &net).is_err());
        assert!(check("game.optifine", &json!({"instance": "a"}), &net).is_ok());
    }

    #[test]
    fn settings_cannot_be_erased() {
        for bad in [json!({"patch": {"modules": null}}), json!({"patch": {"dirs": null}}), json!({"patch": {"ownsGame": false}})] {
            assert!(check("settings.update", &bad, &[]).is_err(), "{bad}");
        }
        assert!(check("settings.update", &json!({"patch": {"ui": {"theme": null}}}), &[]).is_ok());
    }
}
