//! Careful edits of `options.txt`. Only the lines that change are touched: order, unknown keys,
//! line endings and odd bytes of other lines stay exactly as the game wrote them.

use pumice_base::prelude::*;

pub struct Options {
    lines: Vec<Vec<u8>>,
    eol: &'static [u8],
}

impl Options {
    pub fn parse(bytes: &[u8]) -> Self {
        // The game writes the line endings of the platform.
        let windows = if bytes.is_empty() { cfg!(windows) } else { bytes.windows(2).any(|w| w == b"\r\n") };
        let mut lines: Vec<Vec<u8>> =
            bytes.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l).to_vec()).collect();
        if lines.last().is_some_and(Vec::is_empty) {
            lines.pop();
        }
        Self { lines, eol: if windows { b"\r\n" } else { b"\n" } }
    }

    /// A file that does not exist yet is an empty one: the game fills in its defaults.
    pub fn read(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(b) => Ok(Self::parse(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::parse(b"")),
            Err(e) => Err(Error::from(e).context("Reading options.txt")),
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        fsx::write_atomic(path, &self.render())
    }

    pub fn render(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for l in &self.lines {
            out.extend_from_slice(l);
            out.extend_from_slice(self.eol);
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        let i = self.position(key)?;
        std::str::from_utf8(&self.lines[i][key.len() + 1..]).ok()
    }

    pub fn set(&mut self, key: &str, value: &str) {
        let line = format!("{key}:{value}").into_bytes();
        match self.position(key) {
            Some(i) => self.lines[i] = line,
            None => self.lines.push(line),
        }
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// A list such as `resourcePacks`. An unreadable value is an error, so that the user's list
    /// is never replaced by accident.
    pub fn list(&self, key: &str) -> Result<Vec<String>> {
        match self.get(key).map(str::trim) {
            None | Some("") => Ok(vec![]),
            Some(v) => serde_json::from_str(v).map_err(|_| {
                Error::corrupt(format!("options.txt has a \"{key}\" line that Pumice cannot read"))
                    .key("error.skins.options")
                    .hint("Open the game once, change any setting and close it, so that it writes the file again.")
            }),
        }
    }

    pub fn set_list(&mut self, key: &str, values: &[String]) {
        self.set(key, &json!(values).to_string());
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.lines.iter().position(|l| l.strip_prefix(key.as_bytes()).is_some_and(|r| r.first() == Some(&b':')))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_lines_survive() {
        let before =
            b"version:3955\r\nfov:0.5\r\nresourcePacks:[\"vanilla\",\"file/Faithful.zip\"]\r\nkey_x:a:b\r\nodd\xff\r\n";
        let mut o = Options::parse(before);
        assert_eq!(o.render(), before);
        assert_eq!(o.get("key_x"), Some("a:b"));
        assert_eq!(o.get("fo"), None);
        let mut l = o.list("resourcePacks").unwrap();
        l.push("file/mine.zip".into());
        o.set_list("resourcePacks", &l);
        o.set("modelPart_hat", "false");
        let want = b"version:3955\r\nfov:0.5\r\nresourcePacks:[\"vanilla\",\"file/Faithful.zip\",\"file/mine.zip\"]\r\nkey_x:a:b\r\nodd\xff\r\nmodelPart_hat:false\r\n";
        assert_eq!(o.render(), want);
        assert_eq!(o.flag("modelPart_hat"), Some(false));
    }

    #[test]
    fn unix_and_missing_files() {
        let mut o = Options::parse(b"a:1\nb:2");
        o.set("a", "3");
        assert_eq!(o.render(), b"a:3\nb:2\n");
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("options.txt");
        let mut o = Options::read(&p).unwrap();
        o.set("x", "y");
        o.write(&p).unwrap();
        assert_eq!(Options::read(&p).unwrap().get("x"), Some("y"));
    }

    #[test]
    fn broken_lists_are_refused() {
        assert!(Options::parse(b"resourcePacks:[oops").list("resourcePacks").is_err());
        assert!(Options::parse(b"resourcePacks:").list("resourcePacks").unwrap().is_empty());
    }
}
