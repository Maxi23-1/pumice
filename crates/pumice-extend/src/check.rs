//! Shared by the theme and the plugin manifest readers: collect every problem with its location
//! instead of stopping at the first one.

use pumice_base::prelude::*;
use serde_json::Map;

/// One problem in a theme or plugin file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "FileIssue")]
pub struct Issue {
    /// Where, for example `tokens.dark.--p-bg` or `permissions.net[1]`.
    pub path: String,
    pub reason: String,
}

#[derive(Default)]
pub struct Check {
    pub issues: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl Check {
    pub fn error(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        self.issues.push(Issue { path: path.into(), reason: reason.into() });
    }

    pub fn warn(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        self.warnings.push(Issue { path: path.into(), reason: reason.into() });
    }

    /// A one-line text. Missing is an error only when `required`.
    pub fn text(&mut self, o: &Map<String, Value>, key: &str, max: usize, required: bool) -> String {
        match o.get(key) {
            None | Some(Value::Null) => {
                if required {
                    self.error(key, "this field is required");
                }
                String::new()
            }
            Some(Value::String(s)) => {
                let s = s.trim();
                if s.is_empty() && required {
                    self.error(key, "this field is empty");
                } else if s.chars().count() > max {
                    self.error(key, format!("this is longer than {max} characters"));
                } else if s.chars().any(|c| c.is_control() && c != '\n') {
                    self.error(key, "control characters are not allowed");
                }
                s.to_string()
            }
            Some(_) => {
                self.error(key, "expected text");
                String::new()
            }
        }
    }

    pub fn https(&mut self, o: &Map<String, Value>, key: &str) -> String {
        let s = self.text(o, key, 300, false);
        if !s.is_empty() && !url::Url::parse(&s).is_ok_and(|u| u.scheme() == "https") {
            self.error(key, "expected an https address");
        }
        s
    }

    pub fn unknown_keys(&mut self, o: &Map<String, Value>, prefix: &str, known: &[&str]) {
        for k in o.keys().filter(|k| !known.contains(&k.as_str())) {
            self.warn(format!("{prefix}{k}"), "unknown field, ignored");
        }
    }

    /// Turn the collected problems into one error, with all of them in `details`.
    pub fn into_result(self, what: &str) -> Result<()> {
        let Some(first) = self.issues.first() else { return Ok(()) };
        let more = match self.issues.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        Err(Error::invalid(format!("{what}: {}: {}{more}", first.path, first.reason)).details(json!({ "issues": self.issues })))
    }
}

/// Lowercase letters, digits and dashes.
pub fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        // Refuses names such as `con` that Windows keeps for itself.
        && fsx::safe_join(Path::new("x"), s).is_ok()
}
