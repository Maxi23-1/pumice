//! Removes personal data from text that a player may paste in public.

use regex::{Captures, Regex};
use std::sync::LazyLock;

struct Patterns {
    win_home: Regex,
    unix_home: Regex,
    args: Regex,
    json_secret: Regex,
    session: Regex,
    bearer: Regex,
    jwt: Regex,
    player: Regex,
    player_uuid: Regex,
    connect: Regex,
    email: Regex,
    ipv4: Regex,
    ipv6: Regex,
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("built-in pattern")
}

static P: LazyLock<Patterns> = LazyLock::new(|| Patterns {
    // The name may hold spaces, so it runs up to the next separator when there is one.
    win_home: re(r#"(?i)([a-z]:[\\/]+(?:users|documents and settings)[\\/]+)([^\\/:*?"<>|\r\n]+)([\\/])"#),
    unix_home: re(r#"(/(?:home|Users)/)([^/\s:"']+)"#),
    args: re(
        r#"(?i)(--(?:accessToken|session|uuid|xuid|clientId|username|userProperties|profileProperties)[=\s,]+)("[^"]*"|\{[^}]*\}|[^\s,\]]+)"#,
    ),
    json_secret: re(
        r#"(?i)("?(?:access_?token|refresh_?token|session_?id|client_?token|id_token|password|authorization|x-?auth-?token)"?\s*[:=]\s*"?)([^\s",}]+)"#,
    ),
    session: re(r"(?i)(session id is |token:)([^\s)]+)"),
    bearer: re(r"(?i)(bearer\s+)([a-z0-9._~+/=-]{8,})"),
    jwt: re(r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]*)?"),
    player: re(r"(?m)(Setting user: |UUID of player )(\S+)"),
    player_uuid: re(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b"),
    connect: re(r"(Connecting to )([^\s,]+)(, ?[0-9]+)"),
    email: re(r"[A-Za-z0-9._%+-]+@[A-Za-z][A-Za-z0-9-]*(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b"),
    ipv4: re(
        r"(^|[^0-9A-Za-z._+-])((?:(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9]))($|[^0-9A-Za-z._+-]|\.(?:\s|$))",
    ),
    ipv6: re(r"(?i)(^|[^0-9a-z:.])((?:[0-9a-f]{1,4}:){4,7}[0-9a-f]{1,4}|(?:[0-9a-f]{1,4}:){2,6}(?::[0-9a-f]{1,4}){1,5}|fe80::[0-9a-f:]+)"),
});

/// Replace user names, tokens, addresses and e-mails with neutral placeholders.
pub fn redact(text: &str) -> String {
    let p = &*P;
    // Names learned from paths and log lines are removed everywhere else too.
    let mut names: Vec<String> = Vec::new();
    let mut learn = |s: &str| {
        let s = s.trim();
        let generic = ["user", "users", "public", "default", "admin", "administrator", "root", "runner", "minecraft", "player"];
        if s.chars().count() >= 4 && !generic.contains(&s.to_ascii_lowercase().as_str()) && !names.iter().any(|n| n == s) {
            names.push(s.to_string());
        }
    };
    p.win_home.captures_iter(text).for_each(|c| learn(&c[2]));
    p.unix_home.captures_iter(text).for_each(|c| learn(&c[2]));
    p.player.captures_iter(text).for_each(|c| learn(&c[2]));

    let mut out = text.to_string();
    let mut apply = |re: &Regex, with: &dyn Fn(&Captures) -> String| {
        if let std::borrow::Cow::Owned(s) = re.replace_all(&out, with) {
            out = s;
        }
    };
    apply(&p.win_home, &|c| format!("{}<user>{}", &c[1], &c[3]));
    apply(&p.unix_home, &|c| format!("{}<user>", &c[1]));
    apply(&p.args, &|c| format!("{}<hidden>", &c[1]));
    apply(&p.session, &|c| format!("{}<hidden>", &c[1]));
    apply(&p.bearer, &|c| format!("{}<hidden>", &c[1]));
    apply(&p.json_secret, &|c| format!("{}<hidden>", &c[1]));
    apply(&p.jwt, &|_| "<token>".into());
    apply(&p.player, &|c| format!("{}<player>", &c[1]));
    apply(&p.player_uuid, &|_| "<uuid>".into());
    apply(&p.connect, &|c| format!("{}<server>{}", &c[1], &c[3]));
    apply(&p.email, &|_| "<email>".into());
    let ip = |c: &Captures| {
        if &c[2] == "127.0.0.1" || &c[2] == "0.0.0.0" { c[0].to_string() } else { format!("{}<ip>{}", &c[1], &c[3]) }
    };
    // Twice: neighbouring addresses share the separator that the pattern consumes.
    apply(&p.ipv4, &ip);
    apply(&p.ipv4, &ip);
    apply(&p.ipv6, &|c| format!("{}<ip>", &c[1]));

    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        if let Ok(re) = Regex::new(&format!(r"(?i)(^|[^\p{{L}}0-9_]){}($|[^\p{{L}}0-9_])", regex::escape(&n))) {
            out = re.replace_all(&out, "${1}<user>${2}").into_owned();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_people() {
        let out = redact(
            "C:\\Users\\Ana Perez\\AppData\\x.jar\n/home/marta/.minecraft\n/Users/steve9/Library\nhello Marta, bye\n\
             [12:00:00] [main/INFO]: Setting user: DragonKid99\nDragonKid99 joined the game",
        );
        for leak in ["Ana", "Perez", "marta", "Marta", "steve9", "DragonKid99"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        assert!(out.contains("C:\\Users\\<user>\\AppData\\x.jar"));
        assert!(out.contains("[12:00:00] [main/INFO]"), "times are not addresses");
    }

    #[test]
    fn hides_arguments_in_any_form() {
        // Forge and NeoForge print a list, others a command line.
        let out = redact(
            "ModLauncher running: args [--username, Steve77, --version, 1.20.1, --uuid, 0123abc, --xuid, 2535405, --clientId, Zm9v]\n\
             java --username=Steve77 --xuid 2535405 --version 1.20.1",
        );
        for leak in ["Steve77", "0123abc", "2535405", "Zm9v"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        assert!(out.contains("--version, 1.20.1") && out.contains("--version 1.20.1"), "{out}");
    }

    #[test]
    fn hides_secrets_and_addresses() {
        let out = redact(
            "java --accessToken abc.def --username Kid --uuid 0123 --version 1.21.1 \"accessToken\":\"s3cr3t\"\n\
             (Session ID is token:aaaa:bbbb) eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc\nAuthorization: Bearer abcdefghijkl\n\
             Connecting to play.example.net, 25565\nfrom 83.45.12.7:25565 and 10.0.0.2, 10.0.0.3 at 2001:db8:0:1:2:3:4:5 mail kid@example.com.",
        );
        for leak in [
            "abc.def",
            "Kid",
            "0123 ",
            "s3cr3t",
            "aaaa",
            "bbbb",
            "eyJ",
            "abcdefghijkl",
            "play.example",
            "83.45",
            "10.0.0",
            "2001:db8",
            "kid@",
        ] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        assert!(out.contains("--version 1.21.1"));
    }

    #[test]
    fn keeps_what_helps() {
        let s = "sodium-fabric-0.6.0+mc1.21.1.jar create@0.5.1.f forge-47.2.0.1.jar 127.0.0.1 java.lang.Foo@1a2b version 0.92.2+1.20.1 (net::ERR)";
        assert_eq!(redact(s), s);
    }
}
