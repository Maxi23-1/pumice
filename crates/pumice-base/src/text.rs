//! Translatable text produced by the backend.
//!
//! The core never picks a language. It sends a key, the arguments, and an English rendering;
//! the UI translates when it knows the key and falls back to English when it does not.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Text {
    /// Translation key, for example `task.instance.install`.
    pub key: String,
    /// English rendering, always present.
    pub en: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub args: Map<String, Value>,
}

impl Text {
    /// Build from a template such as `"Installing {name}"`. Prefer the [`text!`](crate::text!) macro.
    pub fn new(key: &str, template: &str, args: Vec<(&str, Value)>) -> Self {
        let mut en = template.to_string();
        let mut map = Map::new();
        for (name, value) in args {
            let shown = match &value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            en = en.replace(&format!("{{{name}}}"), &shown);
            map.insert(name.to_string(), value);
        }
        Self { key: key.to_string(), en, args: map }
    }

    /// Text that must not be translated, such as a file name.
    pub fn raw(s: impl Into<String>) -> Self {
        Self { key: String::new(), en: s.into(), args: Map::new() }
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.en)
    }
}

/// `text!("task.instance.install", "Installing {name}", name = instance.name)`
///
/// Keys and templates must be string literals: `scripts/collect-texts.mjs` reads them from the
/// source to keep the locale files complete.
#[macro_export]
macro_rules! text {
    ($key:literal, $en:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::text::Text::new($key, $en, vec![$((stringify!($name), $crate::serde_json::json!($value))),*])
    };
}
