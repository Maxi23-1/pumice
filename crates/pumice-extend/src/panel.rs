//! Panels are described, not drawn: a plugin returns this tree and the launcher renders it with its
//! own components. No plugin code or markup ever reaches the webview.

use pumice_base::prelude::*;

const MAX_NODES: usize = 3000;
const MAX_DEPTH: usize = 16;
const MAX_TEXT: usize = 40_000;
const MAX_IMAGE: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PanelTone")]
pub enum Tone {
    #[default]
    Normal,
    Muted,
    Accent,
    Ok,
    Warn,
    Danger,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PanelButtonStyle")]
pub enum ButtonStyle {
    Primary,
    #[default]
    Normal,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PanelInputKind")]
pub enum InputKind {
    #[default]
    Text,
    Number,
    Multiline,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PanelChartKind")]
pub enum ChartKind {
    #[default]
    Bar,
    Line,
    Area,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PanelChartSeries")]
pub struct ChartSeries {
    pub name: String,
    /// One value per label. `null` leaves a gap.
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PanelChoice")]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PanelListItem")]
pub struct ListItem {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub meta: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Makes the row clickable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub value: Value,
}

/// One element of a panel. `action` is the name sent back in the event when the element is used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PanelNode {
    Text {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    Heading {
        text: String,
        /// 1 to 3.
        #[serde(default = "two")]
        level: u8,
    },
    /// Markdown without raw HTML and without images.
    Markdown {
        text: String,
    },
    Button {
        label: String,
        action: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        value: Value,
        #[serde(default)]
        style: ButtonStyle,
        #[serde(default)]
        disabled: bool,
        /// Ask this before sending the event.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm: Option<String>,
    },
    List {
        items: Vec<ListItem>,
        /// Shown when there are no items.
        #[serde(default)]
        empty: String,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<Value>>,
    },
    Input {
        label: String,
        action: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        kind: InputKind,
    },
    Select {
        label: String,
        action: String,
        value: String,
        options: Vec<Choice>,
    },
    Switch {
        label: String,
        action: String,
        value: bool,
        #[serde(default)]
        description: String,
    },
    Progress {
        /// 0 to 1, or null for an unknown amount.
        value: Option<f64>,
        #[serde(default)]
        label: String,
        #[serde(default)]
        tone: Tone,
    },
    Image {
        /// `$PLUGIN/<file>` or a `data:image/...;base64,` address. Web addresses are refused.
        src: String,
        #[serde(default)]
        alt: String,
        /// Width in pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
    },
    Chart {
        #[serde(default)]
        kind: ChartKind,
        labels: Vec<String>,
        series: Vec<ChartSeries>,
        /// Written after each value, such as `h`.
        #[serde(default)]
        unit: String,
    },
    Row {
        children: Vec<PanelNode>,
        /// Break into several lines when there is no space.
        #[serde(default)]
        wrap: bool,
    },
    Column {
        children: Vec<PanelNode>,
    },
    Card {
        children: Vec<PanelNode>,
        #[serde(default)]
        title: String,
    },
}

fn two() -> u8 {
    2
}

/// Turn what a plugin returned into a tree the UI can trust. A list becomes a column, and nothing
/// becomes an empty column.
pub fn read(plugin: &str, v: Value) -> Result<PanelNode> {
    let v = match v {
        Value::Null => json!({ "type": "column", "children": [] }),
        Value::Array(a) => json!({ "type": "column", "children": a }),
        v => v,
    };
    // Checked on the raw value first: decoding recurses.
    measure(&v, 0, &mut 0)?;
    let mut node: PanelNode =
        serde_json::from_value(v).map_err(|e| Error::external(format!("The panel of the plugin is not valid: {e}")))?;
    clean(plugin, &mut node)?;
    Ok(node)
}

fn measure(v: &Value, depth: usize, count: &mut usize) -> Result<()> {
    *count += 1;
    // Every node takes two levels of JSON: the object and its list of children.
    if depth > MAX_DEPTH * 2 || *count > MAX_NODES * 10 {
        return Err(Error::external("The panel of the plugin is too large"));
    }
    match v {
        Value::Array(a) => a.iter().try_for_each(|x| measure(x, depth + 1, count)),
        Value::Object(o) => o.values().try_for_each(|x| measure(x, depth + 1, count)),
        Value::String(s) if s.len() > MAX_TEXT && !s.starts_with("data:image/") => {
            Err(Error::external("A text in the panel of the plugin is too long"))
        }
        _ => Ok(()),
    }
}

fn clean(plugin: &str, n: &mut PanelNode) -> Result<()> {
    match n {
        PanelNode::Heading { level, .. } => *level = (*level).clamp(1, 3),
        // A remote image would tell its server that the panel was opened.
        PanelNode::Markdown { text } => *text = text.replace("![", "["),
        PanelNode::Progress { value, .. } => *value = value.map(|v| v.clamp(0.0, 1.0)),
        PanelNode::Image { src, .. } => *src = image(plugin, src)?,
        PanelNode::List { items, .. } => {
            for i in items {
                if let Some(s) = &mut i.image {
                    *s = image(plugin, s)?;
                }
            }
        }
        PanelNode::Row { children, .. } | PanelNode::Column { children } | PanelNode::Card { children, .. } => {
            children.iter_mut().try_for_each(|c| clean(plugin, c))?
        }
        _ => {}
    }
    Ok(())
}

/// Package files become asset paths that start with `/plugin/`; pass those through `assetUrl()`.
fn image(plugin: &str, src: &str) -> Result<String> {
    if let Some(file) = src.strip_prefix("$PLUGIN/") {
        let p = fsx::safe_join(Path::new(""), file)?;
        return Ok(format!("/plugin/{plugin}/{}", fsx::rel_str(Path::new(""), &p).unwrap_or_default()));
    }
    let data = ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,", "data:image/gif;base64,"]
        .iter()
        .find_map(|p| src.strip_prefix(p));
    match data {
        Some(d) if d.len() <= MAX_IMAGE && d.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)) => Ok(src.to_string()),
        _ => Err(Error::external("Images in plugin panels must be files of the plugin or small data addresses")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trees_are_checked() {
        let n = read("com.a.b", json!([{"type": "heading", "text": "Hi", "level": 9}, {"type": "image", "src": "$PLUGIN/a.png"}, {"type":"markdown","text":"![x](https://evil.test/p.png)"}])).unwrap();
        let PanelNode::Column { children } = n else { panic!() };
        assert_eq!(children[0], PanelNode::Heading { text: "Hi".into(), level: 3 });
        assert!(matches!(&children[1], PanelNode::Image { src, .. } if src == "/plugin/com.a.b/a.png"));
        assert!(matches!(&children[2], PanelNode::Markdown { text } if !text.contains("![")));
        for bad in [
            json!({"type": "html", "text": "<script>"}),
            json!({"type": "image", "src": "https://evil.test/x.png"}),
            json!({"type": "image", "src": "$PLUGIN/../../secret.png"}),
            json!({"type": "image", "src": "data:image/svg+xml;base64,AAAA"}),
            json!({"type": "image", "src": "data:image/png;base64,\"onload"}),
            json!({"type": "text", "text": "x".repeat(MAX_TEXT + 1)}),
        ] {
            assert!(read("com.a.b", bad.clone()).is_err(), "{bad}");
        }
        let mut deep = json!({"type": "text", "text": "x"});
        for _ in 0..60 {
            deep = json!({"type": "column", "children": [deep]});
        }
        assert!(read("com.a.b", deep).is_err());
    }
}
