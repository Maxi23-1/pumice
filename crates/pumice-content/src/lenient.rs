//! Reading metadata as it is found in real mods: JSON with comments, trailing commas and raw
//! line breaks inside strings, and the small part of YAML that plugin descriptions use.

use pumice_base::prelude::*;
use serde_json::Map;

/// Parse strict JSON first; on failure, repair the usual mistakes and try again.
pub fn json(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(v) = serde_json::from_slice(bytes) {
        return Ok(v);
    }
    let text = String::from_utf8_lossy(bytes);
    Ok(serde_json::from_str(&repair(&text))?)
}

fn repair(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + 16);
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                out.push('"');
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        '\\' => match it.next() {
                            Some(e @ ('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' | 'u')) => {
                                out.push('\\');
                                out.push(e);
                            }
                            // A backslash before a real line break continues the string.
                            Some('\n') | None => {}
                            // `\'` and friends are not JSON; the character itself was meant.
                            Some(e) => out.push(e),
                        },
                        '\n' => out.push_str("\\n"),
                        '\r' => {}
                        '\t' => out.push_str("\\t"),
                        c if c.is_control() => {}
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            '/' if it.peek() == Some(&'/') => {
                while it.peek().is_some_and(|c| *c != '\n') {
                    it.next();
                }
            }
            '/' if it.peek() == Some(&'*') => {
                it.next();
                let mut star = false;
                for c in it.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                }
            }
            '}' | ']' => {
                // Drop a comma that has nothing after it.
                let kept = out.trim_end();
                if kept.ends_with(',') {
                    let len = kept.len() - 1;
                    out.truncate(len);
                }
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// Enough YAML for `plugin.yml`: nested maps, lists, inline lists, quoted text and block text.
pub fn yaml(bytes: &[u8]) -> Value {
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    let mut p = Yaml { lines, at: 0 };
    p.block(0, 0)
}

struct Yaml<'a> {
    lines: Vec<&'a str>,
    at: usize,
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start_matches([' ', '\t']).len()
}

fn blank(l: &str) -> bool {
    let t = l.trim();
    t.is_empty() || t.starts_with('#') || t == "---" || t == "..."
}

impl Yaml<'_> {
    fn peek(&mut self) -> Option<(usize, String)> {
        while let Some(l) = self.lines.get(self.at) {
            if !blank(l) {
                return Some((indent(l), l.trim().to_string()));
            }
            self.at += 1;
        }
        None
    }

    fn block(&mut self, min: usize, depth: usize) -> Value {
        // Real descriptions are three levels deep; the limit stops hostile files.
        let Some((level, first)) = self.peek().filter(|(i, _)| *i >= min && depth < 16) else { return Value::Null };
        if first.starts_with("- ") || first == "-" {
            let mut list = Vec::new();
            while let Some((i, l)) = self.peek() {
                let Some(rest) = l.strip_prefix('-').filter(|_| i == level) else { break };
                let rest = rest.trim().to_string();
                self.at += 1;
                if rest.is_empty() {
                    list.push(self.block(level + 1, depth + 1));
                } else if let Some((k, v)) = split_key(&rest).filter(|_| !rest.starts_with(['"', '\'', '['])) {
                    // `- name: X` followed by deeper keys.
                    let mut m = Map::new();
                    m.insert(k, scalar(&v));
                    if self.peek().is_some_and(|(j, l)| j > level && !l.starts_with('-'))
                        && let Value::Object(more) = self.block(level + 1, depth + 1)
                    {
                        m.extend(more);
                    }
                    list.push(Value::Object(m));
                } else {
                    list.push(scalar(&rest));
                }
            }
            return Value::Array(list);
        }
        let mut map = Map::new();
        while let Some((i, l)) = self.peek() {
            if i < level {
                break;
            }
            self.at += 1;
            let Some((k, v)) = split_key(&l).filter(|_| i == level) else { continue };
            let value = if v.is_empty() {
                // Lists may sit at the same level as their key.
                match self.peek() {
                    Some((j, l)) if j > level || (j == level && l.starts_with('-')) => self.block(j, depth + 1),
                    _ => Value::Null,
                }
            } else if v.starts_with(['|', '>']) {
                let folded = v.starts_with('>');
                let mut parts = Vec::new();
                while let Some(l) = self.lines.get(self.at).filter(|l| l.trim().is_empty() || indent(l) > level) {
                    parts.push(l.trim());
                    self.at += 1;
                }
                Value::String(parts.join(if folded { " " } else { "\n" }).trim().to_string())
            } else {
                scalar(&v)
            };
            map.insert(k, value);
        }
        Value::Object(map)
    }
}

fn split_key(l: &str) -> Option<(String, String)> {
    let (k, v) = match l.split_once(": ") {
        Some((k, v)) => (k, v),
        None => (l.strip_suffix(':')?, ""),
    };
    let v = v.trim();
    let v = if v.starts_with('#') { "" } else { v };
    Some((k.trim().trim_matches(['"', '\'']).to_string(), v.to_string()))
}

fn scalar(s: &str) -> Value {
    let s = s.trim();
    if let Some(q) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let inner = &s[1..];
        let end = inner.rfind(q).unwrap_or(inner.len());
        let inner = &inner[..end];
        return Value::String(if q == '"' { inner.replace("\\n", "\n").replace("\\\"", "\"") } else { inner.replace("''", "'") });
    }
    let s = s.split(" #").next().unwrap_or(s).trim();
    if let Some(list) = s.strip_prefix('[') {
        let list = list.trim_end_matches(']');
        return Value::Array(list.split(',').map(str::trim).filter(|x| !x.is_empty()).map(scalar).collect());
    }
    match s {
        "true" | "yes" => Value::Bool(true),
        "false" | "no" => Value::Bool(false),
        // Numbers stay text on purpose: `1.20` is a version, not 1.2.
        _ => Value::String(s.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_what_mods_really_contain() {
        let v = json(b"\xef\xbb\xbf{ // comment\n \"a\": \"line one\nline two\", /* x */ \"url\": \"https://x.y//z\", \"b\": [1,2,],\n \"c\": \"it\\'s\", }").unwrap();
        assert_eq!(v["a"], "line one\nline two");
        assert_eq!(v["url"], "https://x.y//z");
        assert_eq!(v["b"], json!([1, 2]));
        assert_eq!(v["c"], "it's");
        assert!(json(b"{\"a\": ").is_err());
        assert!(json(b"").is_err());
    }

    #[test]
    fn reads_plugin_yaml() {
        let v = yaml(
            b"# hi\nname: Essentials\nversion: '2.20'\napi-version: 1.20\nauthors: [A, \"B\"]\ndepend:\n- Vault\n- LuckPerms\ndescription: >\n  long\n  text\ndependencies:\n  server:\n    Vault:\n      load: BEFORE\n      required: true\ncommands:\n  x:\n    usage: /x\n",
        );
        assert_eq!(v["name"], "Essentials");
        assert_eq!(v["api-version"], "1.20");
        assert_eq!(v["authors"], json!(["A", "B"]));
        assert_eq!(v["depend"], json!(["Vault", "LuckPerms"]));
        assert_eq!(v["description"], "long text");
        assert_eq!(v["dependencies"]["server"]["Vault"]["required"], true);
        assert_eq!(v["commands"]["x"]["usage"], "/x");
        assert_eq!(yaml(b""), Value::Null);
        yaml("- - -\n - :\n: x\n  é: [".as_bytes());
    }
}
