//! A loader's version file on top of the vanilla one it inherits from.

use super::maven::Coord;
use super::model::{Arguments, Library, VersionJson};

/// Child first for libraries, parent first for arguments, and the child wins on single values.
pub fn merge(parent: &VersionJson, child: &VersionJson) -> VersionJson {
    let mut out = parent.clone();
    out.id = child.id.clone();
    out.inherits_from = None;
    if child.main_class.is_some() {
        out.main_class = child.main_class.clone();
    }
    if child.minecraft_arguments.is_some() {
        out.minecraft_arguments = child.minecraft_arguments.clone();
    }
    if let Some(c) = &child.arguments {
        let mut args = parent.arguments.clone().unwrap_or_default();
        args.game.extend(c.game.iter().cloned());
        args.jvm.extend(c.jvm.iter().cloned());
        out.arguments = Some(args);
    }
    if child.logging.is_some() {
        out.logging = child.logging.clone();
    }
    // `kind` and `release_time` stay with the game: loaders put their build date there.
    out.libraries = child.libraries.iter().chain(&parent.libraries).cloned().collect();
    out
}

/// Keep the first library for each `group:artifact[:classifier]`. Call it after the rules were
/// applied: the same name appears with several versions for different systems.
pub fn dedup(libs: Vec<Library>) -> Vec<Library> {
    let mut seen = std::collections::HashSet::new();
    libs.into_iter()
        .filter(|l| match Coord::parse(&l.name) {
            Ok(c) => {
                // Old natives share their name with the Java library they belong to.
                let key = if l.natives.is_some() { format!("{}#natives", c.key()) } else { c.key() };
                seen.insert(key)
            }
            Err(_) => true,
        })
        .collect()
}

impl VersionJson {
    /// Arguments in the current shape, whichever format the file uses.
    pub fn args(&self) -> Arguments {
        use super::model::Arg;
        let mut a = self.arguments.clone().unwrap_or_default();
        if let Some(line) = &self.minecraft_arguments {
            let old = line.split_whitespace().map(|s| Arg::Plain(s.to_string()));
            a.game = old.chain(a.game).collect();
        }
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn child_wins_where_it_should() {
        let parent: VersionJson = serde_json::from_value(json!({
            "id": "1.20.1", "type": "release", "mainClass": "V", "releaseTime": "2023-06-12T13:25:51+00:00",
            "arguments": {"game": ["--a"], "jvm": ["-Da"], "default-user-jvm": [{"value": "-XX:+UseZGC"}]},
            "javaVersion": {"component": "java-runtime-gamma", "majorVersion": 17},
            "logging": {"client": {"argument": "-Dx=${path}", "file": {"id": "c.xml", "sha1": "a", "size": 1, "url": "u"}, "type": "log4j2-xml"}},
            "libraries": [{"name": "org.ow2.asm:asm:9.3"}, {"name": "org.lwjgl:lwjgl:3.3.1"}, {"name": "org.lwjgl:lwjgl:3.3.1:natives-windows"}]
        }))
        .unwrap();
        let child: VersionJson = serde_json::from_value(json!({
            "id": "forge", "inheritsFrom": "1.20.1", "type": "release", "mainClass": "F", "releaseTime": "2025-01-01T00:00:00+00:00",
            "logging": {}, "arguments": {"game": ["--b"], "jvm": ["-Db"]},
            "libraries": [{"name": "org.ow2.asm:asm:9.8"}]
        }))
        .unwrap();
        let m = merge(&parent, &child);
        assert_eq!(m.id, "forge");
        assert_eq!(m.main_class.as_deref(), Some("F"));
        assert_eq!(m.release_time.as_deref(), Some("2023-06-12T13:25:51+00:00"));
        assert!(m.logging.unwrap().client.is_none(), "an empty logging block switches the config off");
        let a = m.arguments.unwrap();
        assert_eq!((a.game.len(), a.jvm.len(), a.default_user_jvm.len()), (2, 2, 1));
        assert_eq!(m.java_version.unwrap().major_version, 17);
        let names: Vec<_> = dedup(m.libraries).into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["org.ow2.asm:asm:9.8", "org.lwjgl:lwjgl:3.3.1", "org.lwjgl:lwjgl:3.3.1:natives-windows"]);
    }

    #[test]
    fn natives_do_not_hide_their_library() {
        let libs: Vec<Library> = serde_json::from_value(json!([
            {"name": "org.lwjgl:lwjgl:3.2.2"},
            {"name": "org.lwjgl:lwjgl:3.2.2", "natives": {"windows": "natives-windows"}},
            {"name": "org.lwjgl:lwjgl:3.2.2"}
        ]))
        .unwrap();
        assert_eq!(dedup(libs).len(), 2);
    }
}
