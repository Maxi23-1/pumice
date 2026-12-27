//! Server descriptions: text components, plain strings and `§` codes, flattened into spans.

use pumice_base::prelude::*;

/// Enough for any real description; stops hostile ones.
const MAX_CHARS: usize = 8192;
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Motd {
    /// Without formatting.
    pub plain: String,
    /// Consecutive pieces of text. Line breaks are `\n` inside the text.
    pub spans: Vec<MotdSpan>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MotdSpan {
    pub text: String,
    /// `#rrggbb`, or null for the default colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underlined: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strikethrough: bool,
    /// Random changing characters in the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub obfuscated: bool,
}

const COLORS: [(char, &str, &str); 16] = [
    ('0', "black", "#000000"),
    ('1', "dark_blue", "#0000aa"),
    ('2', "dark_green", "#00aa00"),
    ('3', "dark_aqua", "#00aaaa"),
    ('4', "dark_red", "#aa0000"),
    ('5', "dark_purple", "#aa00aa"),
    ('6', "gold", "#ffaa00"),
    ('7', "gray", "#aaaaaa"),
    ('8', "dark_gray", "#555555"),
    ('9', "blue", "#5555ff"),
    ('a', "green", "#55ff55"),
    ('b', "aqua", "#55ffff"),
    ('c', "red", "#ff5555"),
    ('d', "light_purple", "#ff55ff"),
    ('e', "yellow", "#ffff55"),
    ('f', "white", "#ffffff"),
];

impl Motd {
    /// Text with `§` codes.
    pub fn from_legacy(s: &str) -> Self {
        let mut b = Builder::default();
        b.legacy(s, &MotdSpan::default());
        b.finish()
    }

    /// A text component in JSON form: a string, an object or an array.
    pub fn from_json(v: &Value) -> Self {
        let mut b = Builder::default();
        b.component(v, &MotdSpan::default(), 0);
        b.finish()
    }
}

#[derive(Default)]
struct Builder {
    spans: Vec<MotdSpan>,
    chars: usize,
}

impl Builder {
    fn push(&mut self, text: &str, style: &MotdSpan) {
        let room = MAX_CHARS.saturating_sub(self.chars);
        let text: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).take(room).collect();
        if text.is_empty() {
            return;
        }
        self.chars += text.chars().count();
        if let Some(last) = self.spans.last_mut() {
            let same = MotdSpan { text: String::new(), ..last.clone() } == MotdSpan { text: String::new(), ..style.clone() };
            if same {
                last.text.push_str(&text);
                return;
            }
        }
        self.spans.push(MotdSpan { text, ..style.clone() });
    }

    fn legacy(&mut self, s: &str, base: &MotdSpan) {
        let mut style = base.clone();
        let mut run = String::new();
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if c != '§' {
                run.push(c);
                continue;
            }
            let Some(code) = it.next() else { break };
            self.push(&run, &style);
            run.clear();
            let code = code.to_ascii_lowercase();
            match code {
                'k' => style.obfuscated = true,
                'l' => style.bold = true,
                'm' => style.strikethrough = true,
                'n' => style.underlined = true,
                'o' => style.italic = true,
                'r' => style = base.clone(),
                // Bungee's hex form: §x§r§r§g§g§b§b
                'x' => {
                    let digits: String = it.clone().take(12).collect();
                    let hex: String = digits.chars().skip(1).step_by(2).collect();
                    let marks = digits.chars().step_by(2).filter(|c| *c == '§').count();
                    if marks == 6 && hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                        style = MotdSpan { color: Some(format!("#{}", hex.to_ascii_lowercase())), ..Default::default() };
                        it.by_ref().take(12).for_each(drop);
                    }
                }
                // A colour also switches formatting off.
                _ => {
                    if let Some((.., hex)) = COLORS.iter().find(|(c, ..)| *c == code) {
                        style = MotdSpan { color: Some((*hex).into()), ..Default::default() };
                    }
                }
            }
        }
        self.push(&run, &style);
    }

    fn component(&mut self, v: &Value, parent: &MotdSpan, depth: usize) {
        if depth > MAX_DEPTH || self.chars >= MAX_CHARS {
            return;
        }
        match v {
            Value::String(s) => self.legacy(s, parent),
            Value::Number(_) | Value::Bool(_) => self.legacy(&v.to_string(), parent),
            Value::Null => {}
            // The first item is the parent of the rest.
            Value::Array(items) => {
                let style = items.first().map_or_else(|| parent.clone(), |f| style_of(f, parent));
                for (i, item) in items.iter().enumerate() {
                    self.component(item, if i == 0 { parent } else { &style }, depth + 1);
                }
            }
            Value::Object(o) => {
                let style = style_of(v, parent);
                if let Some(t) = o.get("text").or_else(|| o.get("")) {
                    self.component(t, &style, depth + 1);
                } else if let Some(key) = o.get("translate").and_then(Value::as_str) {
                    // Without the game's language files, the fallback and the arguments are all there is.
                    let args = o.get("with").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                    let pattern = o.get("fallback").and_then(Value::as_str).unwrap_or(key);
                    self.translate(pattern, args, &style, depth);
                } else if let Some(k) = o.get("keybind").and_then(Value::as_str) {
                    self.legacy(k, &style);
                }
                for e in o.get("extra").and_then(Value::as_array).into_iter().flatten() {
                    self.component(e, &style, depth + 1);
                }
            }
        }
    }

    fn translate(&mut self, pattern: &str, args: &[Value], style: &MotdSpan, depth: usize) {
        let mut parts = pattern.split("%s");
        self.legacy(parts.next().unwrap_or(""), style);
        let mut args = args.iter();
        for p in parts {
            if let Some(a) = args.next() {
                self.component(a, style, depth + 1);
            }
            self.legacy(p, style);
        }
    }

    fn finish(self) -> Motd {
        let all: String = self.spans.iter().map(|s| s.text.as_str()).collect();
        let plain = all.lines().map(str::trim).collect::<Vec<_>>().join("\n").trim().to_string();
        Motd { plain, spans: self.spans }
    }
}

fn style_of(v: &Value, parent: &MotdSpan) -> MotdSpan {
    let Value::Object(o) = v else { return parent.clone() };
    // Some servers send "true" as text.
    let flag = |k: &str, inherited: bool| match o.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true",
        Some(Value::Number(n)) => n.as_i64() == Some(1),
        _ => inherited,
    };
    let color = o.get("color").and_then(Value::as_str).and_then(|c| {
        let c = c.to_ascii_lowercase();
        if c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|d| d.is_ascii_hexdigit()) {
            return Some(c);
        }
        COLORS.iter().find(|(_, n, _)| *n == c).map(|(.., hex)| (*hex).to_string())
    });
    MotdSpan {
        text: String::new(),
        color: color.or_else(|| parent.color.clone()),
        bold: flag("bold", parent.bold),
        italic: flag("italic", parent.italic),
        underlined: flag("underlined", parent.underlined),
        strikethrough: flag("strikethrough", parent.strikethrough),
        obfuscated: flag("obfuscated", parent.obfuscated),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(m: &Motd) -> Vec<(&str, Option<&str>, bool)> {
        m.spans.iter().map(|s| (s.text.as_str(), s.color.as_deref(), s.bold)).collect()
    }

    #[test]
    fn legacy_codes() {
        let m = Motd::from_legacy("§aGreen §lbold§r plain §cred§");
        assert_eq!(m.plain, "Green bold plain red");
        assert_eq!(
            show(&m),
            [
                ("Green ", Some("#55ff55"), false),
                ("bold", Some("#55ff55"), true),
                (" plain ", None, false),
                ("red", Some("#ff5555"), false)
            ]
        );
        let m = Motd::from_legacy("§l§x§F§f§0§0§1§1hex");
        assert_eq!(show(&m), [("hex", Some("#ff0011"), false)]);
        assert_eq!(Motd::from_legacy("  a  \n  b ").plain, "a\nb");
    }

    #[test]
    fn components() {
        let m = Motd::from_json(&json!({
            "text": "Donut ", "color": "#00A6FF", "bold": true,
            "extra": ["\n", {"text": "white", "color": "white", "bold": false}, {"text": "§cinner"}, 5]
        }));
        assert_eq!(m.plain, "Donut\nwhiteinner5");
        assert_eq!(
            show(&m),
            [
                ("Donut \n", Some("#00a6ff"), true),
                ("white", Some("#ffffff"), false),
                ("inner", Some("#ff5555"), false),
                ("5", Some("#00a6ff"), true)
            ]
        );
        let m = Motd::from_json(&json!([{"text": "a", "color": "red"}, "b"]));
        assert_eq!(show(&m), [("ab", Some("#ff5555"), false)]);
        let m = Motd::from_json(&json!({"translate": "x.y", "fallback": "Hi %s!", "with": [{"text": "you"}]}));
        assert_eq!(m.plain, "Hi you!");
        assert_eq!(Motd::from_json(&json!("§6Gold")).plain, "Gold");
        assert_eq!(Motd::from_json(&Value::Null), Motd::default());
        let mut deep = json!("x");
        for _ in 0..90 {
            deep = json!({"text": "", "extra": [deep]});
        }
        Motd::from_json(&deep);
        assert_eq!(Motd::from_json(&json!("y".repeat(100_000))).plain.len(), MAX_CHARS);
    }
}
