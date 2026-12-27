//! `options.txt`: change single keys and leave everything else exactly as it was.

use pumice_base::prelude::*;

/// The file as a list of lines, so that order, unknown keys and broken lines survive.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    lines: Vec<String>,
}

pub fn path(ctx: &Ctx, instance: &str) -> PathBuf {
    ctx.paths.game_dir(instance).join("options.txt")
}

impl Options {
    pub fn parse(text: &str) -> Self {
        Self { lines: text.lines().map(str::to_string).collect() }
    }

    /// An instance that never ran has no file yet.
    pub fn load(file: &Path) -> Result<Self> {
        match std::fs::read(file) {
            Ok(b) => Ok(Self::parse(&String::from_utf8_lossy(&b))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::from(e).context("Reading options.txt")),
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        fsx::write_atomic(file, self.text().as_bytes())
    }

    pub fn text(&self) -> String {
        self.lines.iter().map(|l| format!("{l}\n")).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
    }

    pub fn set(&mut self, key: &str, value: Option<&str>) {
        let at = self.lines.iter().position(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':')));
        match (at, value) {
            (Some(i), Some(v)) => self.lines[i] = format!("{key}:{v}"),
            (None, Some(v)) => self.lines.push(format!("{key}:{v}")),
            (Some(i), None) => {
                self.lines.remove(i);
            }
            (None, None) => {}
        }
    }
}

/// A key or a value that would break the line format is refused.
pub fn check(key: &str, value: &str) -> Result<()> {
    let key_ok = !key.is_empty() && key.len() < 100 && key.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    if !key_ok || value.contains(['\n', '\r']) || value.len() > 10_000 {
        return Err(Error::invalid(format!("\"{key}\" is not a valid game option")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_only_what_it_should() {
        let text = "version:4671\nrenderDistance:12\nrenderDistanceX:1\nkey_key.jump:key.keyboard.space\nresourcePacks:[\"vanilla\"]\n";
        let mut o = Options::parse(text);
        assert_eq!(o.get("renderDistance"), Some("12"));
        assert_eq!(o.get("key_key.jump"), Some("key.keyboard.space"));
        assert_eq!(o.get("render"), None);
        o.set("renderDistance", Some("8"));
        o.set("maxFps", Some("120"));
        assert_eq!(o.text(), text.replace("Distance:12", "Distance:8") + "maxFps:120\n");
        o.set("maxFps", None);
        o.set("renderDistance", Some("12"));
        assert_eq!(o.text(), text);
        assert!(check("renderDistance", "8").is_ok());
        assert!(check("a:b", "8").is_err() && check("a", "1\nb:2").is_err());
    }
}
