//! CSS, the untrusted kind. Text is tokenised by `cssparser`, turned into a tree, checked against
//! allow-lists and written out again from that tree. Nothing a theme author typed is copied.
//!
//! `cssparser` was chosen over `lightningcss`: the latter is still an alpha, pulls in a typed model
//! of every property, and passes what it does not know through as "unparsed" values, which would
//! need this same token walk anyway.

use cssparser::{Parser, Token};
use pumice_base::prelude::*;
use std::collections::HashSet;

const MAX_DEPTH: usize = 24;
const MAX_CSS: usize = 256 * 1024;
const MAX_RULES: usize = 4000;
/// Secure dialogs sit above this, so a theme can never cover them.
pub const MAX_Z_INDEX: i32 = 100;

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Ident(String),
    At(String),
    Hash(String),
    Str(String),
    Url(String),
    Delim(char),
    Num {
        v: f32,
        int: Option<i32>,
        sign: bool,
    },
    Pct {
        v: f32,
        sign: bool,
    },
    Dim {
        v: f32,
        unit: String,
        sign: bool,
    },
    Ws,
    Colon,
    Semi,
    Comma,
    Match(&'static str),
    Func(String, Vec<Node>),
    /// Contents of `(`, `[` or `{`.
    Block(char, Vec<Node>),
    Bad(&'static str),
}
use Node::*;

fn tree(p: &mut Parser<'_>, depth: usize) -> Vec<Node> {
    let mut out = vec![];
    while let Ok(t) = p.next_including_whitespace() {
        let t = t.clone();
        let node = match t {
            Token::Ident(s) => Ident(s.to_string()),
            Token::AtKeyword(s) => At(s.to_ascii_lowercase()),
            Token::Hash(s) | Token::IDHash(s) => Hash(s.to_string()),
            Token::QuotedString(s) => Str(s.to_string()),
            Token::UnquotedUrl(s) => Url(s.to_string()),
            Token::Delim('\\') => Bad("a stray backslash"),
            Token::Delim(c) => Delim(c),
            Token::Number { value, int_value, has_sign } => Num { v: value, int: int_value, sign: has_sign },
            Token::Percentage { unit_value, has_sign, .. } => Pct { v: unit_value * 100.0, sign: has_sign },
            Token::Dimension { value, unit, has_sign, .. } => Dim { v: value, unit: unit.to_string(), sign: has_sign },
            Token::WhiteSpace(_) | Token::Comment(_) => Ws,
            Token::Colon => Colon,
            Token::Semicolon => Semi,
            Token::Comma => Comma,
            Token::IncludeMatch => Match("~="),
            Token::DashMatch => Match("|="),
            Token::PrefixMatch => Match("^="),
            Token::SuffixMatch => Match("$="),
            Token::SubstringMatch => Match("*="),
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                if depth >= MAX_DEPTH {
                    Bad("nesting that is too deep")
                } else {
                    let inner = p
                        .parse_nested_block(|p| Ok::<_, cssparser::ParseError<()>>(tree(p, depth + 1)))
                        .unwrap_or_else(|_| vec![Bad("an unreadable block")]);
                    match t {
                        Token::Function(name) => function(name.to_ascii_lowercase(), inner),
                        Token::ParenthesisBlock => Block('(', inner),
                        Token::SquareBracketBlock => Block('[', inner),
                        _ => Block('{', inner),
                    }
                }
            }
            Token::CDO | Token::CDC => Bad("an HTML comment"),
            Token::BadUrl(_) => Bad("a broken url()"),
            Token::BadString(_) => Bad("an unclosed string"),
            Token::CloseParenthesis | Token::CloseSquareBracket | Token::CloseCurlyBracket => Bad("a stray bracket"),
        };
        out.push(node);
    }
    out
}

/// `url("x")` arrives as a function with a string; give both spellings one shape.
fn function(name: String, args: Vec<Node>) -> Node {
    if name != "url" {
        return Func(name, args);
    }
    match trim(&args) {
        [Str(s)] => Url(s.clone()),
        _ => Bad("a url() with modifiers"),
    }
}

fn parse(text: &str) -> Vec<Node> {
    let mut p = Parser::new(text);
    p.set_nested_block_limit((MAX_DEPTH + 8) as u8);
    let nodes = tree(&mut p, 0);
    if p.is_exhausted() { nodes } else { vec![Bad("nesting that is too deep")] }
}

fn trim(mut n: &[Node]) -> &[Node] {
    while let [Ws, rest @ ..] = n {
        n = rest;
    }
    while let [rest @ .., Ws] = n {
        n = rest;
    }
    n
}

/// Whether two tokens would read as something else when written side by side.
fn merges(a: &Node, b: &Node) -> bool {
    let word = matches!(b, Ident(_) | Func(..) | Url(_) | Num { .. } | Dim { .. } | Pct { .. } | Delim('-'));
    match a {
        Ident(_) | At(_) | Hash(_) | Dim { .. } => word || matches!(b, Block('(', _)),
        Num { .. } => word || matches!(b, Delim('%' | '.')),
        Delim('#' | '-' | '@' | '+') => word,
        Delim('.') => matches!(b, Num { .. } | Dim { .. } | Pct { .. }),
        Delim('/') => matches!(b, Delim('*')),
        Delim('~' | '|' | '^' | '$' | '*') => matches!(b, Delim('=' | '|')),
        _ => false,
    }
}

fn write(nodes: &[Node], out: &mut String) {
    let signed = |out: &mut String, sign: bool, v: f32| {
        if sign && v >= 0.0 {
            out.push('+');
        }
        out.push_str(&number(v));
    };
    for (i, n) in nodes.iter().enumerate() {
        if i > 0 && merges(&nodes[i - 1], n) {
            out.push_str("/**/");
        }
        match n {
            Ident(s) => ident(s, out),
            At(s) => {
                out.push('@');
                ident(s, out);
            }
            Hash(s) => {
                out.push('#');
                // Colours may start with a digit, which an identifier may not.
                if s.chars().all(|c| c.is_ascii_alphanumeric()) { out.push_str(s) } else { ident(s, out) }
            }
            Str(s) => string(s, out),
            Url(s) => {
                out.push_str("url(");
                string(s, out);
                out.push(')');
            }
            // The space keeps `</style>` and `<!--` out of the result.
            Delim('<') => out.push_str(if matches!(nodes.get(i + 1), Some(Delim('=') | Ws)) { "<" } else { "< " }),
            Delim(c) => out.push(*c),
            Num { v, sign, .. } => signed(out, *sign, *v),
            Pct { v, sign } => {
                signed(out, *sign, *v);
                out.push('%');
            }
            Dim { v, unit, sign } => {
                signed(out, *sign, *v);
                // `1e3` must not be read back as a number with an exponent.
                if unit.starts_with(['e', 'E']) && unit[1..].starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                    out.push_str("\\65 ");
                    out.push_str(&unit[1..]);
                } else {
                    ident(unit, out);
                }
            }
            Ws => out.push(' '),
            Colon => out.push(':'),
            Semi => out.push(';'),
            Comma => out.push(','),
            Match(s) => out.push_str(s),
            Func(name, args) => {
                ident(name, out);
                out.push('(');
                write(args, out);
                out.push(')');
            }
            Block(open, inner) => {
                out.push(*open);
                write(inner, out);
                out.push(match open {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                });
            }
            // Never produced for accepted input: `Bad` is refused by every check.
            Bad(_) => {}
        }
    }
}

fn text_of(nodes: &[Node]) -> String {
    let mut s = String::new();
    write(trim(nodes), &mut s);
    s
}

fn ident(s: &str, out: &mut String) {
    // Writing into a String cannot fail.
    let _ = cssparser::serialize_identifier(s, out);
}

fn string(s: &str, out: &mut String) {
    let mut t = String::new();
    let _ = cssparser::serialize_string(s, &mut t);
    out.push_str(&t.replace('<', "\\3c "));
}

fn number(v: f32) -> String {
    if v.is_finite() { format!("{}", (v as f64 * 1e5).round() / 1e5) } else { "0".into() }
}

/// First thing in the tree that must never appear in a value, a prelude or a selector.
fn find_bad(nodes: &[Node]) -> Option<&'static str> {
    nodes.iter().find_map(|n| match n {
        Bad(why) => Some(*why),
        Func(_, a) | Block(_, a) => find_bad(a),
        _ => None,
    })
}

// ---- design tokens ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TokenKind {
    Color,
    /// `r g b`, used inside `rgb(var(--p-shadow) / a)`.
    Triplet,
    Font,
    /// Allowed range in pixels; `rem` and `em` count as 16.
    Length(f32, f32),
    Number(f32, f32),
    Shadow,
    Time,
    Ease,
}

/// Every token a theme may set. `--p-scale` is missing on purpose: text size belongs to the user.
pub const TOKENS: &[(&str, TokenKind)] = {
    use TokenKind::*;
    &[
        ("--p-bg", Color),
        ("--p-sheet", Color),
        ("--p-card", Color),
        ("--p-raise", Color),
        ("--p-hover", Color),
        ("--p-press", Color),
        ("--p-line", Color),
        ("--p-line-strong", Color),
        ("--p-ink", Color),
        ("--p-ink-2", Color),
        ("--p-ink-3", Color),
        ("--p-accent", Color),
        ("--p-accent-hover", Color),
        ("--p-accent-press", Color),
        ("--p-accent-ink", Color),
        ("--p-accent-text", Color),
        ("--p-accent-soft", Color),
        ("--p-accent-line", Color),
        ("--p-side", Color),
        ("--p-ok", Color),
        ("--p-ok-soft", Color),
        ("--p-warn", Color),
        ("--p-warn-soft", Color),
        ("--p-danger", Color),
        ("--p-danger-soft", Color),
        ("--p-info", Color),
        ("--p-info-soft", Color),
        ("--p-scrim", Color),
        ("--p-shadow", Triplet),
        ("--p-font", Font),
        ("--p-font-display", Font),
        ("--p-font-mono", Font),
        ("--p-weight", Number(200.0, 700.0)),
        ("--p-weight-strong", Number(400.0, 900.0)),
        ("--p-text-xs", Length(9.0, 18.0)),
        ("--p-text-s", Length(10.0, 20.0)),
        ("--p-text-m", Length(11.0, 22.0)),
        ("--p-text-l", Length(12.0, 28.0)),
        ("--p-text-xl", Length(14.0, 40.0)),
        ("--p-text-2xl", Length(16.0, 56.0)),
        ("--p-text-3xl", Length(18.0, 72.0)),
        ("--p-radius-s", Length(0.0, 999.0)),
        ("--p-radius-m", Length(0.0, 999.0)),
        ("--p-radius-l", Length(0.0, 999.0)),
        ("--p-radius-full", Length(0.0, 999.0)),
        ("--p-border", Length(0.0, 6.0)),
        ("--p-density", Number(0.6, 1.5)),
        ("--p-gap", Length(0.0, 40.0)),
        ("--p-pad", Length(0.0, 64.0)),
        ("--p-control", Length(22.0, 72.0)),
        ("--p-control-s", Length(18.0, 60.0)),
        ("--p-row", Length(28.0, 120.0)),
        ("--p-elev-1", Shadow),
        ("--p-elev-2", Shadow),
        ("--p-elev-3", Shadow),
        ("--p-edge", Shadow),
        ("--p-edge-press", Shadow),
        ("--p-fast", Time),
        ("--p-med", Time),
        ("--p-slow", Time),
        ("--p-ease", Ease),
    ]
};

pub fn token_kind(name: &str) -> Option<TokenKind> {
    TOKENS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

/// Parse a token value by its type and return a canonical spelling, or say what is wrong with it.
pub fn token_value(name: &str, value: &str) -> std::result::Result<String, String> {
    let kind = token_kind(name).ok_or("this is not a design token")?;
    if value.len() > 600 {
        return Err("the value is too long".into());
    }
    typed(kind, &parse(value))
}

fn typed(kind: TokenKind, nodes: &[Node]) -> std::result::Result<String, String> {
    if let Some(bad) = find_bad(nodes) {
        return Err(format!("it contains {bad}"));
    }
    let n = trim(nodes);
    if n.is_empty() {
        return Err("the value is empty".into());
    }
    let ok = match kind {
        TokenKind::Color => is_color(n),
        TokenKind::Triplet => {
            let parts: Vec<_> = n.iter().filter(|x| **x != Ws).collect();
            parts.len() == 3 && parts.iter().all(|x| matches!(x, Num { int: Some(0..=255), .. }))
        }
        TokenKind::Font => is_font(n),
        TokenKind::Length(min, max) => return length(n, min, max).map(|_| text_of(n)),
        TokenKind::Number(min, max) => match n {
            [Num { v, .. }] if (min..=max).contains(v) => true,
            [Num { .. }] => return Err(format!("the number must be between {min} and {max}")),
            _ => false,
        },
        TokenKind::Shadow => is_shadow(n),
        TokenKind::Time => match n {
            [Dim { v, unit, .. }] => {
                let ms = if unit.eq_ignore_ascii_case("s") { v * 1000.0 } else { *v };
                if !unit.eq_ignore_ascii_case("ms") && !unit.eq_ignore_ascii_case("s") {
                    false
                } else if !(0.0..=2000.0).contains(&ms) {
                    return Err("the time must be between 0 and 2000 ms".into());
                } else {
                    true
                }
            }
            _ => false,
        },
        TokenKind::Ease => match n {
            [Ident(s)] => matches!(s.as_str(), "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out"),
            [Func(f, a)] if f == "cubic-bezier" => {
                let args = split(a, &Comma);
                args.len() == 4 && args.iter().all(|x| matches!(trim(x), [Num { v, .. }] if v.abs() <= 4.0))
            }
            _ => false,
        },
    };
    if ok {
        return Ok(text_of(n));
    }
    Err(match kind {
        TokenKind::Color => "expected a colour such as #1b2a3c, rgb(27 42 60 / 0.5) or oklch(0.6 0.1 250)",
        TokenKind::Triplet => "expected three numbers from 0 to 255, such as 12 20 34",
        TokenKind::Font => "expected font names separated by commas, such as \"Inter\", sans-serif",
        TokenKind::Length(..) => "expected a length such as 12px or 0.75rem",
        TokenKind::Number(..) => "expected a plain number",
        TokenKind::Shadow => "expected a shadow such as 0 2px 6px rgb(0 0 0 / 0.2), or none",
        TokenKind::Time => "expected a time such as 180ms",
        TokenKind::Ease => "expected a curve such as cubic-bezier(0.2, 0.75, 0.25, 1)",
    }
    .into())
}

fn split<'a>(nodes: &'a [Node], sep: &Node) -> Vec<&'a [Node]> {
    nodes.split(|n| n == sep).collect()
}

fn var_of(n: &Node, want: impl Fn(TokenKind) -> bool) -> bool {
    matches!(n, Func(f, a) if f == "var" && matches!(trim(a), [Ident(name)] if token_kind(name).is_some_and(&want)))
}

fn is_color(n: &[Node]) -> bool {
    match n {
        [Hash(h)] => matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()),
        [Ident(s)] => matches!(s.to_ascii_lowercase().as_str(), "transparent" | "white" | "black"),
        [f @ Func(..)] if var_of(f, |k| k == TokenKind::Color) => true,
        [Func(f, a)] if f == "color-mix" => {
            let parts = split(a, &Comma);
            let [space, x, y] = parts.as_slice() else { return false };
            let space_ok = matches!(trim(space), [Ident(i), Ws, Ident(s)]
                if i == "in" && matches!(s.as_str(), "srgb" | "oklab" | "oklch" | "lab" | "lch" | "hsl" | "hwb"));
            space_ok
                && [x, y].iter().all(|c| match trim(c) {
                    [c, Ws, Pct { .. }] | [c] => is_color(std::slice::from_ref(c)),
                    _ => false,
                })
        }
        [Func(f, a)] if matches!(f.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch") => {
            let a = trim(a);
            // `rgb(var(--p-shadow) / 0.2)`
            if let Some(first) = a.first()
                && var_of(first, |k| k == TokenKind::Triplet)
            {
                let rest: Vec<_> = a[1..].iter().filter(|x| **x != Ws).collect();
                return matches!(rest.as_slice(), [] | [Delim('/'), Num { .. } | Pct { .. }]);
            }
            let mut parts = 0;
            for x in a {
                match x {
                    Num { .. } | Pct { .. } => parts += 1,
                    Dim { unit, .. } if matches!(unit.as_str(), "deg" | "turn" | "rad" | "grad") => parts += 1,
                    Ident(s) if s == "none" => parts += 1,
                    Ws | Comma | Delim('/') => {}
                    _ => return false,
                }
            }
            parts == 3 || parts == 4
        }
        _ => false,
    }
}

fn length(n: &[Node], min: f32, max: f32) -> std::result::Result<(), String> {
    let px = match n {
        [Num { v: 0.0, .. }] => 0.0,
        [Dim { v, unit, .. }] if unit == "px" => *v,
        [Dim { v, unit, .. }] if matches!(unit.as_str(), "rem" | "em") => v * 16.0,
        [Func(f, a)] if f == "calc" && is_calc(a) => return Ok(()),
        [f @ Func(..)] if var_of(f, |k| matches!(k, TokenKind::Length(..))) => return Ok(()),
        _ => return Err("expected a length such as 12px or 0.75rem".into()),
    };
    if (min..=max).contains(&px) { Ok(()) } else { Err(format!("the length must be between {min}px and {max}px")) }
}

fn is_calc(n: &[Node]) -> bool {
    !trim(n).is_empty()
        && n.iter().all(|x| match x {
            Num { .. } | Ws | Delim('+' | '-' | '*' | '/') => true,
            Dim { unit, .. } => matches!(unit.as_str(), "px" | "rem" | "em"),
            Block('(', a) => is_calc(a),
            f => var_of(f, |k| matches!(k, TokenKind::Length(..) | TokenKind::Number(..))),
        })
}

fn is_font(n: &[Node]) -> bool {
    let plain = |s: &str| !s.is_empty() && s.len() <= 60 && s.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c));
    let parts = split(n, &Comma);
    parts.len() <= 16
        && parts.iter().all(|p| match trim(p) {
            [Str(s)] => plain(s),
            [f @ Func(..)] => var_of(f, |k| k == TokenKind::Font),
            [] => false,
            words => words.iter().all(|w| matches!(w, Ws) || matches!(w, Ident(s) if plain(s))),
        })
}

fn is_shadow(n: &[Node]) -> bool {
    if matches!(n, [Ident(s)] if s == "none") {
        return true;
    }
    let parts = split(n, &Comma);
    parts.len() <= 6
        && parts.iter().all(|p| {
            let mut p: Vec<&Node> = p.iter().filter(|x| **x != Ws).collect();
            if matches!(p.first(), Some(Ident(s)) if s == "inset") {
                p.remove(0);
            }
            let Some((color, lengths)) = p.split_last() else { return false };
            (2..=4).contains(&lengths.len())
                && lengths.iter().all(|l| length(std::slice::from_ref(*l), -200.0, 200.0).is_ok())
                && is_color(std::slice::from_ref(*color))
        })
}

// ---- free CSS ---------------------------------------------------------------------------------

/// Something the sanitizer took out of a theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "CssRemoved")]
pub struct Removed {
    /// The rule or declaration, shortened.
    pub what: String,
    pub reason: String,
}

pub struct Sanitized {
    pub css: String,
    pub removed: Vec<Removed>,
}

/// Functions that can appear in a value. Anything able to load, read or draw foreign data is absent:
/// `src()`, `image()`, `image-set()`, `attr()`, `element()`, `paint()`, `env()`, `expression()`.
const FUNCTIONS: &[&str] = &[
    "var",
    "calc",
    "min",
    "max",
    "clamp",
    "round",
    "mod",
    "rem",
    "abs",
    "sign",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "pow",
    "sqrt",
    "hypot",
    "log",
    "exp",
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
    "linear-gradient",
    "radial-gradient",
    "conic-gradient",
    "repeating-linear-gradient",
    "repeating-radial-gradient",
    "repeating-conic-gradient",
    "matrix",
    "matrix3d",
    "translate",
    "translatex",
    "translatey",
    "translatez",
    "translate3d",
    "scale",
    "scalex",
    "scaley",
    "scalez",
    "scale3d",
    "rotate",
    "rotatex",
    "rotatey",
    "rotatez",
    "rotate3d",
    "skew",
    "skewx",
    "skewy",
    "perspective",
    "blur",
    "brightness",
    "contrast",
    "drop-shadow",
    "grayscale",
    "hue-rotate",
    "invert",
    "opacity",
    "saturate",
    "sepia",
    "cubic-bezier",
    "steps",
    "linear",
    "minmax",
    "repeat",
    "fit-content",
    "inset",
    "circle",
    "ellipse",
    "polygon",
    "rect",
    "xywh",
    "path",
    "stylistic",
    "styleset",
    "character-variant",
    "swash",
    "ornaments",
    "annotation",
];

/// Pseudo-classes and pseudo-elements that take arguments.
const PSEUDO_FUNCTIONS: &[&str] =
    &["is", "not", "where", "has", "nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type", "lang", "dir"];

/// Attributes whose value is user input or an address. Matching on them can leak it.
const PRIVATE_ATTRIBUTES: &[&str] =
    &["value", "href", "src", "srcset", "srcdoc", "action", "content", "title", "alt", "placeholder", "aria-label"];

const FORBIDDEN_PROPERTIES: &[&str] =
    &["behavior", "-moz-binding", "app-region", "-webkit-app-region", "overlay", "src", "-webkit-user-modify", "all"];

const STRING_PROPERTIES: &[&str] =
    &["font-family", "font", "font-feature-settings", "font-variation-settings", "grid-template-areas", "grid-template", "grid-area"];

struct Sanitizer<'a> {
    asset: &'a dyn Fn(&str) -> Option<String>,
    removed: Vec<Removed>,
    /// Names defined by the theme. They get a prefix so that they cannot replace the app's own.
    keyframes: HashSet<String>,
    keyframes_css: String,
    rules: usize,
}

/// Clean a theme's CSS. `asset` maps a relative file of the package to the address the UI loads it
/// from, or `None` when there is no such file.
///
/// The result only applies below `<body>` and never inside `[data-secure]`: `@scope` leaves those
/// elements out whatever the selectors say. A webview without `@scope` ignores the whole block.
pub fn sanitize(css: &str, asset: &dyn Fn(&str) -> Option<String>) -> Sanitized {
    let mut s = Sanitizer { asset, removed: vec![], keyframes: HashSet::new(), keyframes_css: String::new(), rules: 0 };
    if css.len() > MAX_CSS {
        s.drop("css", format!("it is larger than {} KB", MAX_CSS / 1024));
        return Sanitized { css: String::new(), removed: s.removed };
    }
    let nodes = parse(css);
    collect_keyframes(&nodes, &mut s.keyframes);
    let mut body = String::new();
    s.rules(&nodes, false, &mut body);
    let css = if body.is_empty() && s.keyframes_css.is_empty() {
        String::new()
    } else {
        format!("@layer theme{{\n{}@scope (body > :not([data-secure])) to ([data-secure]){{\n{body}}}\n}}\n", s.keyframes_css)
    };
    Sanitized { css, removed: s.removed }
}

fn collect_keyframes(nodes: &[Node], out: &mut HashSet<String>) {
    for (i, n) in nodes.iter().enumerate() {
        match n {
            At(a) if a.ends_with("keyframes") => {
                if let Some(Ident(name) | Str(name)) = nodes[i + 1..].iter().find(|x| **x != Ws) {
                    out.insert(name.clone());
                }
            }
            Block('{', inner) => collect_keyframes(inner, out),
            _ => {}
        }
    }
}

fn frame_name(name: &str) -> String {
    format!("theme-{name}")
}

impl Sanitizer<'_> {
    fn drop(&mut self, what: impl AsRef<str>, reason: impl Into<String>) {
        if self.removed.len() < 200 {
            let what: String = what.as_ref().chars().take(90).collect();
            self.removed.push(Removed { what, reason: reason.into() });
        }
    }

    /// Contents of a stylesheet, a grouping rule or, with `in_style`, a style rule.
    fn rules(&mut self, nodes: &[Node], in_style: bool, out: &mut String) {
        let mut i = 0;
        while i < nodes.len() {
            if matches!(nodes[i], Ws | Semi) {
                i += 1;
                continue;
            }
            let end = nodes[i..].iter().position(|n| matches!(n, Semi | Block('{', _))).map_or(nodes.len(), |p| i + p);
            let head = trim(&nodes[i..end]);
            let block = match nodes.get(end) {
                Some(Block('{', inner)) => Some(inner.as_slice()),
                _ => None,
            };
            i = end + 1;
            self.rules += 1;
            if self.rules > MAX_RULES {
                self.drop("css", format!("only the first {MAX_RULES} rules and declarations are used"));
                return;
            }
            match (head, block) {
                ([], _) => self.drop("{}", "a block without a selector"),
                ([At(name), prelude @ ..], block) => self.at_rule(name, prelude, block, in_style, out),
                ([Ident(p), ..], Some(_)) if p.starts_with("--") => self.drop(text_of(head), "custom properties cannot hold blocks"),
                (selector, Some(inner)) => {
                    if let Err(why) = check_selector(selector) {
                        self.drop(text_of(selector), why);
                        continue;
                    }
                    let mut body = String::new();
                    self.rules(inner, true, &mut body);
                    if !body.is_empty() {
                        out.push_str(&format!("{}{{{body}}}\n", text_of(selector)));
                    }
                }
                (decl, None) if in_style => {
                    if let Some(d) = self.declaration(decl) {
                        out.push_str(&d);
                    }
                }
                (other, None) => self.drop(text_of(other), "this is not a CSS rule"),
            }
        }
    }

    fn at_rule(&mut self, name: &str, prelude: &[Node], block: Option<&[Node]>, in_style: bool, out: &mut String) {
        let label = format!("@{name} {}", text_of(prelude));
        let Some(inner) = block else {
            self.drop(label, "this at-rule is not allowed in themes");
            return;
        };
        match name {
            "media" | "supports" | "container" => {
                if find_bad(prelude).is_some() || !harmless_prelude(prelude) {
                    self.drop(label, "the condition is not allowed");
                    return;
                }
                let mut body = String::new();
                self.rules(inner, in_style, &mut body);
                if !body.is_empty() {
                    out.push_str(&format!("@{name} {}{{{body}}}\n", text_of(prelude)));
                }
            }
            // The whole theme already is one layer.
            "layer" => self.rules(inner, in_style, out),
            "keyframes" | "-webkit-keyframes" if !in_style => self.keyframes_rule(&label, prelude, inner),
            _ => self.drop(label, "this at-rule is not allowed in themes"),
        }
    }

    fn keyframes_rule(&mut self, label: &str, prelude: &[Node], inner: &[Node]) {
        let [Ident(name) | Str(name)] = trim(prelude) else {
            self.drop(label, "the animation needs a name");
            return;
        };
        let mut frames = String::new();
        let mut start = 0;
        for (i, n) in inner.iter().enumerate() {
            let Block('{', decls) = n else { continue };
            let step = trim(&inner[start..i]);
            start = i + 1;
            let ok = !step.is_empty()
                && step.iter().all(|s| {
                    matches!(s, Ws | Comma | Pct { .. })
                        || matches!(s, Ident(w) if w.eq_ignore_ascii_case("from") || w.eq_ignore_ascii_case("to"))
                });
            if !ok {
                self.drop(label, "a step must be from, to or a percentage");
                continue;
            }
            let body: String =
                split(decls, &Semi).into_iter().map(trim).filter(|d| !d.is_empty()).filter_map(|d| self.declaration(d)).collect();
            frames.push_str(&format!("{}{{{body}}}", text_of(step)));
        }
        let mut css = String::from("@keyframes ");
        ident(&frame_name(name), &mut css);
        self.keyframes_css.push_str(&format!("{css}{{{frames}}}\n"));
    }

    fn declaration(&mut self, nodes: &[Node]) -> Option<String> {
        let label = text_of(nodes);
        let (name, value) = match nodes {
            [Ident(n), Colon, v @ ..] | [Ident(n), Ws, Colon, v @ ..] => (n.clone(), trim(v)),
            _ => {
                self.drop(label, "this is not a CSS declaration");
                return None;
            }
        };
        // Layer order already puts a theme last, so priority would only serve to fight the app.
        let value = match value {
            [v @ .., Delim('!'), Ident(i)] | [v @ .., Delim('!'), Ws, Ident(i)] if i.eq_ignore_ascii_case("important") => {
                self.drop(format!("{name}: !important"), "!important is not needed in themes and was left out");
                trim(v)
            }
            v => v,
        };
        match self.value(&name, value) {
            Ok(v) => {
                let mut out = String::new();
                ident(&if name.starts_with("--") { name } else { name.to_ascii_lowercase() }, &mut out);
                Some(format!("{out}:{v};"))
            }
            Err(why) => {
                self.drop(label, why);
                None
            }
        }
    }

    fn value(&mut self, name: &str, value: &[Node]) -> std::result::Result<String, String> {
        if let Some(bad) = find_bad(value) {
            return Err(format!("it contains {bad}"));
        }
        if value.is_empty() {
            return Err("the value is empty".into());
        }
        if name.starts_with("--p-") {
            let kind = token_kind(name).ok_or("this is not a design token")?;
            return typed(kind, value);
        }
        let prop = name.to_ascii_lowercase();
        if FORBIDDEN_PROPERTIES.contains(&prop.as_str()) {
            return Err("this property is not allowed in themes".into());
        }
        match (prop.as_str(), value) {
            ("position", [Ident(v)]) if matches!(v.to_ascii_lowercase().as_str(), "static" | "relative" | "absolute" | "sticky") => {}
            ("position", _) => return Err("only static, relative, absolute and sticky are allowed".into()),
            ("z-index", [Ident(v)]) if v.eq_ignore_ascii_case("auto") => {}
            ("z-index", [Num { int: Some(v), .. }]) if (-MAX_Z_INDEX..=MAX_Z_INDEX).contains(v) => {}
            ("z-index", _) => return Err(format!("only plain numbers up to {MAX_Z_INDEX} are allowed")),
            // Decorative glyphs are fine; words could pretend to be part of the launcher.
            ("content", [Str(s)]) if s.chars().count() <= 4 && !s.chars().any(char::is_alphanumeric) => {}
            ("content", [Ident(v)]) if matches!(v.as_str(), "none" | "normal") => {}
            ("content", _) => return Err("only empty strings and symbols are allowed".into()),
            _ => {}
        }
        let strings = prop == "content" || STRING_PROPERTIES.contains(&prop.as_str());
        let mut value = value.to_vec();
        self.clean(&mut value, strings)?;
        if prop == "animation" || prop == "animation-name" {
            for n in &mut value {
                if let Ident(s) = n
                    && self.keyframes.contains(s.as_str())
                {
                    *s = frame_name(s);
                }
            }
        }
        Ok(text_of(&value))
    }

    fn clean(&self, nodes: &mut [Node], strings: bool) -> std::result::Result<(), String> {
        for n in nodes {
            match n {
                Url(u) => {
                    *u = (self.asset)(u).ok_or("url() may only point at an image inside the theme package")?;
                }
                Str(_) if !strings => return Err("text is not allowed here".into()),
                Func(f, a) => {
                    if !FUNCTIONS.contains(&f.as_str()) {
                        return Err(format!("{f}() is not allowed in themes"));
                    }
                    // `path("...")` takes a string of drawing commands.
                    self.clean(a, strings || f == "path")?;
                }
                Block('{', _) => return Err("blocks are not allowed in values".into()),
                Block(_, a) => self.clean(a, strings)?,
                Delim('+' | '-' | '*' | '/') => {}
                At(_) | Semi | Colon | Match(_) | Delim(_) => return Err("this is not a CSS value".into()),
                _ => {}
            }
        }
        Ok(())
    }
}

fn harmless_prelude(nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match n {
        Url(_) | Str(_) | At(_) | Block('{', _) => false,
        Func(_, a) | Block(_, a) => harmless_prelude(a),
        _ => true,
    })
}

fn check_selector(nodes: &[Node]) -> std::result::Result<(), String> {
    if let Some(bad) = find_bad(nodes) {
        return Err(format!("it contains {bad}"));
    }
    for part in split(nodes, &Comma) {
        let outside = match trim(part) {
            [Ident(e)] => e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("body"),
            [Colon, Ident(e)] => e.eq_ignore_ascii_case("root"),
            _ => false,
        };
        if outside {
            return Err("theme CSS starts below body; use design tokens or #root for the whole window".into());
        }
    }
    selector_part(nodes)
}

fn selector_part(nodes: &[Node]) -> std::result::Result<(), String> {
    for n in nodes {
        match n {
            Url(_) | Str(_) | At(_) | Block('{' | '(', _) => return Err("this is not a selector".into()),
            Delim('|') => return Err("namespaces are not allowed".into()),
            Block(_, attr) => {
                let Some(Ident(name)) = trim(attr).first() else { return Err("the attribute has no name".into()) };
                let name = name.to_ascii_lowercase();
                if name.starts_with("data-secure") {
                    return Err("protected dialogs cannot be styled".into());
                }
                if PRIVATE_ATTRIBUTES.contains(&name.as_str()) {
                    return Err(format!("matching on [{name}] could reveal what you type"));
                }
                if attr.iter().any(|x| matches!(x, Func(..) | Block(..) | Url(_) | Delim('|'))) {
                    return Err("this is not a selector".into());
                }
            }
            Func(f, a) => {
                if !PSEUDO_FUNCTIONS.contains(&f.as_str()) {
                    return Err(format!(":{f}() is not allowed in themes"));
                }
                selector_part(a)?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(css: &str) -> Sanitized {
        sanitize(css, &|f| (f == "bg.png").then(|| "/theme/x/bg.png".into()))
    }

    #[test]
    fn keeps_ordinary_css() {
        let s = clean(
            ".card:hover > a, .x[data-kind=\"mod\" i] { background: url(bg.png) center / cover, linear-gradient(90deg, #fff 0%, rgb(0 0 0 / .5)); margin: -4px calc(1px + 2px) }
             .a { color: red; &:hover { color: blue } .b & { top: 0 } @media (width < 600px) { left: 1px } }
             li:nth-child(2n+1)::before { content: \"\"; position: absolute; z-index: 3 }
             @supports (display: grid) { .g { grid-template-areas: \"a b\" \"c c\" } }
             @layer fancy { .l { opacity: .5 } }
             .k { animation: glow 2s infinite; --p-radius-m: 0px; --mine: 4px }
             @keyframes glow { from { opacity: 0 } 50%, to { opacity: 1 } }",
        );
        assert_eq!(s.removed, vec![], "{}", s.css);
        for want in [
            "@layer theme{",
            "to ([data-secure])",
            "url(\"/theme/x/bg.png\") center / cover",
            "margin:-4px calc(1px + 2px);",
            "&:hover{color:blue;}",
            "@media (width < 600px){left:1px;}",
            ":nth-child(2n",
            "+1)",
            "@keyframes theme-glow{from{opacity:0;}50%, to{opacity:1;}}",
            "animation:theme-glow 2s infinite;",
            "--p-radius-m:0px;",
            ".l{opacity:0.5;}",
        ] {
            assert!(s.css.contains(want), "missing {want} in {}", s.css);
        }
        // Reading the result again must not change it: what we checked is what the webview sees.
        let twice = parse(&s.css);
        let mut again = String::new();
        write(&twice, &mut again);
        assert_eq!(parse(&again), twice);
    }

    #[test]
    fn attacks_are_removed() {
        let attacks = [
            "@import url(https://evil.test/a.css);",
            "@import 'https://evil.test/a.css';",
            "@\\69mport 'https://evil.test';",
            "@charset \"utf-7\";",
            "@namespace x url(https://evil.test);",
            "@font-face { font-family: a; src: url(https://evil.test/f) }",
            "@property --x { syntax: '*'; inherits: true }",
            "@page { margin: 0 }",
            "@scope (html) { a { color: red } }",
            ".a { background: url(https://evil.test/x) }",
            ".a { background: url('//evil.test/x') }",
            ".a { background: URL(\"https://evil.test/x\") }",
            ".a { background: u\\72l(https://evil.test/x) }",
            ".a { background: url(../../secret.png) }",
            ".a { background: url(data:image/svg+xml;base64,PHN2Zz4=) }",
            ".a { background: url(javascript:alert(1)) }",
            ".a { background: image-set('https://evil.test/x' 1x) }",
            ".a { background: -webkit-image-set(url(https://evil.test/x) 1x) }",
            ".a { background: src('https://evil.test/x') }",
            ".a { background: image('https://evil.test/x') }",
            ".a { --x: url(https://evil.test/x); background: var(--x) }",
            ".a { --x: 'https://evil.test' }",
            ".a { cursor: url(https://evil.test/c), auto }",
            ".a { width: expression(alert(1)) }",
            ".a { behavior: url(x.htc) }",
            ".a { -moz-binding: url(x) }",
            ".a { content: attr(value) }",
            ".a::after { content: 'Allow' }",
            ".a::after { content: '\\41llow' }",
            ".a { position: fixed }",
            ".a { POSITION: FIXED }",
            ".a { pos\\69tion: fixed }",
            ".a { --p: fixed; position: var(--p) }",
            ".a { position: -webkit-sticky fixed }",
            ".a { z-index: 99999 }",
            ".a { z-index: calc(99 * 99) }",
            ".a { --z: 9999; z-index: var(--z) }",
            "input[value^='a'] { background: red }",
            "input[VALUE^='a'] { background: red }",
            "input[v\\61lue^='a'] { background: red }",
            ":has(input[value^='a']) { background: red }",
            ".x:not(:is(input[value$='z'])) { color: red }",
            "a[href*='token'] { color: red }",
            "[data-secure] button { display: none }",
            "[data-secure='1'] { display: none }",
            "[DATA-SECURE] { display: none }",
            "[data\\-secure] { display: none }",
            ":is(.a, [data-secure]) * { display: none }",
            ".a { &[data-secure] { display: none } }",
            "@media (min-width: 1px) { [data-secure] { display: none } }",
            "body { display: none }",
            ":root { --p-ink: #000 }",
            ".a { --p-ink: url(x) }",
            ".a { --p-unknown: 1 }",
            "</style><script>alert(1)</script>",
            "<!-- .a { color: red } -->",
            ".a { color: red</style><script>x</script> }",
            ".a { all: initial }",
            ".a { -webkit-app-region: drag }",
            "::slotted(a) { color: red }",
            ".a { background: element(#x) }",
        ];
        for a in attacks {
            let s = clean(a);
            assert!(!s.removed.is_empty(), "nothing reported for {a}: {}", s.css);
            let low = s.css.to_ascii_lowercase().replace("([data-secure]) {", "");
            let body = low.split_once("to ([data-secure]){").map_or("", |x| x.1);
            for bad in [
                "evil",
                "position",
                "z-index",
                "[value",
                "data-secure",
                "script",
                "</",
                "javascript",
                "data:",
                "import",
                "href",
                "attr(",
                "allow",
                "display",
                "drag",
            ] {
                assert!(!body.contains(bad), "{bad} survived in {a}: {}", s.css);
            }
        }
    }

    #[test]
    fn blocks_cannot_be_escaped() {
        // Unbalanced brackets must not close our own @layer and @scope.
        let s = clean("} } } [data-secure] { display:none } .ok { color: red }");
        assert!(!s.css.contains("display"), "{}", s.css);
        let s = clean(".a { color: red; } } * { opacity: 0 }");
        assert_eq!(s.css.matches('{').count(), s.css.matches('}').count());
        let deep = format!("{}{}", ".a{".repeat(500), "}".repeat(500));
        assert!(clean(&deep).css.len() < 200);
        let deep = format!(".a{{width:{}1{}}}", "calc(".repeat(5000), ")".repeat(5000));
        assert!(!clean(&deep).css.contains("calc"));
    }

    #[test]
    fn tokens_are_typed() {
        for (name, good) in [
            ("--p-bg", "#0b1220"),
            ("--p-bg", "oklch(0.6 0.1 250 / 50%)"),
            ("--p-line", "color-mix(in oklch, var(--p-ink) 20%, transparent)"),
            ("--p-shadow", "0 10 20"),
            ("--p-font", "\"JetBrains Mono\", ui-monospace, monospace"),
            ("--p-radius-m", "0.5rem"),
            ("--p-gap", "calc(12px * var(--p-density))"),
            ("--p-elev-2", "0 2px 6px rgb(var(--p-shadow) / 0.12), inset 0 -1px 0 #fff3"),
            ("--p-edge", "none"),
            ("--p-fast", "0.1s"),
            ("--p-ease", "cubic-bezier(0.2, 0.75, 0.25, 1)"),
            ("--p-density", "0.8"),
        ] {
            token_value(name, good).unwrap_or_else(|e| panic!("{name}: {good}: {e}"));
        }
        for (name, bad) in [
            ("--p-bg", "red; } * { display: none"),
            ("--p-bg", "url(https://evil.test)"),
            ("--p-bg", "#12345"),
            ("--p-bg", "var(--p-font)"),
            ("--p-bg", ""),
            ("--p-shadow", "0 0 256"),
            ("--p-font", "\"a\\\"; }\""),
            ("--p-font", "url(x)"),
            ("--p-radius-m", "12"),
            ("--p-text-m", "200px"),
            ("--p-gap", "calc(1px * attr(x))"),
            ("--p-elev-1", "0 0 9999px #000"),
            ("--p-fast", "10s"),
            ("--p-density", "9"),
            ("--p-scale", "2"),
            ("--p-ease", "steps(3)"),
        ] {
            assert!(token_value(name, bad).is_err(), "{name}: {bad} was accepted");
        }
    }
}
