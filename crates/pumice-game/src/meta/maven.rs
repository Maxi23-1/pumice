//! Maven coordinates: `group:artifact:version[:classifier][@ext]`.

use pumice_base::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coord {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
    pub ext: String,
}

impl Coord {
    pub fn parse(s: &str) -> Result<Self> {
        let (body, ext) = s.split_once('@').unwrap_or((s, "jar"));
        let parts: Vec<&str> = body.split(':').collect();
        let ok = (3..=4).contains(&parts.len())
            && parts.iter().chain([&ext]).all(|p| !p.is_empty() && !p.contains(['/', '\\']) && *p != ".." && *p != ".");
        if !ok {
            return Err(Error::corrupt(format!("\"{s}\" is not a library name")));
        }
        Ok(Self {
            group: parts[0].into(),
            artifact: parts[1].into(),
            version: parts[2].into(),
            classifier: parts.get(3).map(|s| s.to_string()),
            ext: ext.into(),
        })
    }

    /// Path inside a repository, with forward slashes.
    pub fn path(&self) -> String {
        let class = self.classifier.as_ref().map(|c| format!("-{c}")).unwrap_or_default();
        format!(
            "{}/{}/{}/{}-{}{class}.{}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version,
            self.artifact,
            self.version,
            self.ext
        )
    }

    /// Two libraries with the same key cannot be on the class path together.
    pub fn key(&self) -> String {
        let class = self.classifier.as_ref().map(|c| format!(":{c}")).unwrap_or_default();
        let ext = if self.ext == "jar" { String::new() } else { format!("@{}", self.ext) };
        format!("{}:{}{class}{ext}", self.group, self.artifact)
    }

    pub fn with_classifier(&self, classifier: &str) -> Self {
        Self { classifier: Some(classifier.into()), ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_keys() {
        let c = Coord::parse("net.neoforged:minecraft-client-patched:26.4.1.7-beta").unwrap();
        assert_eq!(c.path(), "net/neoforged/minecraft-client-patched/26.4.1.7-beta/minecraft-client-patched-26.4.1.7-beta.jar");
        let c = Coord::parse("de.oceanlabs.mcp:mcp_config:1.20.1-20230612.114412:mappings@txt").unwrap();
        assert_eq!(c.path(), "de/oceanlabs/mcp/mcp_config/1.20.1-20230612.114412/mcp_config-1.20.1-20230612.114412-mappings.txt");
        assert_eq!(c.key(), "de.oceanlabs.mcp:mcp_config:mappings@txt");
        for bad in ["a:b", "a:b:c:d:e", "a:../x:1", "a:b:", "..:b:c", "a:b:..", ""] {
            assert!(Coord::parse(bad).is_err(), "{bad}");
        }
    }
}
