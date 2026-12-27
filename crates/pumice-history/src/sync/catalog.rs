//! `options.txt` across game versions: what each key means, since when it exists, which values it
//! takes, and how it was called and written before.
//!
//! Values travel in the form of the newest version that has the key. The version ranges were
//! checked against the catalogue of the Modrinth App (GPL-3.0), which was built from the game's
//! own files.

use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OptionCategory {
    Keybinds,
    Mouse,
    Video,
    Sound,
    Chat,
    Accessibility,
    Language,
    /// Cape, hat, jacket and so on.
    SkinLayers,
    /// Multiplayer and everything else.
    Other,
    /// Keys added by mods.
    Mods,
}

impl OptionCategory {
    pub const ALL: [Self; 10] = [
        Self::Keybinds,
        Self::Mouse,
        Self::Video,
        Self::Sound,
        Self::Chat,
        Self::Accessibility,
        Self::Language,
        Self::SkinLayers,
        Self::Other,
        Self::Mods,
    ];
    pub fn title(self) -> Text {
        match self {
            Self::Keybinds => text!("sync.options.keybinds", "Key bindings"),
            Self::Mouse => text!("sync.options.mouse", "Mouse and movement"),
            Self::Video => text!("sync.options.video", "Video"),
            Self::Sound => text!("sync.options.sound", "Sound"),
            Self::Chat => text!("sync.options.chat", "Chat"),
            Self::Accessibility => text!("sync.options.accessibility", "Accessibility"),
            Self::Language => text!("sync.options.language", "Language"),
            Self::SkinLayers => text!("sync.options.skin", "Skin layers"),
            Self::Other => text!("sync.options.other", "Other"),
            Self::Mods => text!("sync.options.mods", "Settings of mods"),
        }
    }
}

type V = (u32, u32, u32);

/// `1.21.4` and `26.1`. Snapshots and unknown names count as newest: that is where they lead.
pub fn version(mc: &str) -> V {
    let mut parts = mc.split('.').map(str::parse::<u32>);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b)), None, _) => (a, b, 0),
        (Some(Ok(a)), Some(Ok(b)), Some(Ok(c)), None) => (a, b, c),
        _ => {
            // `1.21-rc1` and `1.21 Pre-Release 1` belong to the release they lead to.
            let head = mc.split(['-', ' ']).next().unwrap_or_default();
            if head != mc && head.contains('.') { version(head) } else { NEWEST }
        }
    }
}

const NEWEST: V = (u32::MAX, 0, 0);

#[derive(Debug, Clone, Copy)]
enum Ty {
    Bool,
    Int(i64, i64),
    Num(f64, f64),
    One(&'static [&'static str]),
    /// Like `One`, written in quotes.
    Quoted(&'static [&'static str]),
    Lang,
}

/// Conversions that depend on the version of the game.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    Plain,
    Graphics,
    Clouds,
    Ao,
    Blur,
    Toast,
    ChatPreview,
}

struct Opt {
    key: &'static str,
    cat: OptionCategory,
    ty: Ty,
    since: V,
    until: V,
    turn: Turn,
    /// Earlier names, newest first, with the version in which each stopped being used.
    old: &'static [(&'static str, V)],
}

const fn opt(key: &'static str, cat: OptionCategory, ty: Ty, since: V) -> Opt {
    Opt { key, cat, ty, since, until: NEWEST, turn: Turn::Plain, old: &[] }
}
const fn gone(o: Opt, until: V) -> Opt {
    Opt { until, ..o }
}
const fn turn(o: Opt, turn: Turn, old: &'static [(&'static str, V)]) -> Opt {
    Opt { turn, old, ..o }
}

use OptionCategory::{Accessibility as A, Chat as C, Language as L, Mouse as M, Other as O, Sound as S, Video as Vid};
use Ty::*;
const ANY: V = (0, 0, 0);
const UNIT: Ty = Num(0.0, 1.0);
const LEVELS: &[&str] = &["0", "1", "2"];

const OPTIONS: &[Opt] = &[
    // `fov` is stored as -1 to 1 in every version.
    opt("fov", Vid, Num(-1.0, 1.0), ANY),
    turn(
        opt("graphicsPreset", Vid, Quoted(&["fast", "fancy", "fabulous", "custom"]), ANY),
        Turn::Graphics,
        &[("graphicsMode", (1, 21, 11)), ("fancyGraphics", (1, 16, 0))],
    ),
    turn(opt("ao", Vid, Bool, ANY), Turn::Ao, &[]),
    opt("gamma", Vid, UNIT, ANY),
    opt("renderDistance", Vid, Int(2, 64), (1, 7, 2)),
    opt("simulationDistance", Vid, Int(2, 64), (1, 18, 0)),
    opt("entityDistanceScaling", Vid, Num(0.5, 5.0), (1, 16, 0)),
    opt("guiScale", Vid, Int(0, 8), ANY),
    opt("particles", Vid, One(LEVELS), ANY),
    turn(opt("renderClouds", Vid, One(&["true", "false", "fast"]), ANY), Turn::Clouds, &[("clouds", (1, 8, 0))]),
    opt("cloudRange", Vid, Int(2, 1024), (1, 21, 6)),
    opt("entityShadows", Vid, Bool, (1, 8, 1)),
    opt("bobView", Vid, Bool, ANY),
    opt("enableVsync", Vid, Bool, (1, 3, 1)),
    opt("fullscreen", Vid, Bool, (1, 3, 1)),
    opt("maxFps", Vid, Int(10, 260), (1, 7, 2)),
    opt("inactivityFpsLimit", Vid, Quoted(&["afk", "minimized"]), (1, 21, 2)),
    opt("mipmapLevels", Vid, Int(0, 4), (1, 7, 2)),
    opt("biomeBlendRadius", Vid, Int(0, 7), (1, 13, 0)),
    opt("prioritizeChunkUpdates", Vid, One(LEVELS), (1, 18, 0)),
    opt("attackIndicator", Vid, One(LEVELS), (1, 9, 0)),
    opt("reducedDebugInfo", Vid, Bool, (1, 8, 0)),
    opt("chunkSectionFadeInTime", Vid, Num(0.0, 10.0), (1, 21, 11)),
    opt("cutoutLeaves", Vid, Bool, (1, 21, 11)),
    opt("improvedTransparency", Vid, Bool, (1, 21, 11)),
    opt("vignette", Vid, Bool, (1, 21, 11)),
    opt("textureFiltering", Vid, One(LEVELS), (1, 21, 11)),
    opt("weatherRadius", Vid, Int(0, 64), (1, 21, 11)),
    opt("advancedItemTooltips", Vid, Bool, ANY),
    gone(opt("anaglyph3d", Vid, Bool, ANY), (1, 13, 0)),
    gone(opt("heldItemTooltips", Vid, Bool, (1, 4, 6)), (1, 19, 4)),
    turn(opt("soundCategory_master", S, UNIT, ANY), Turn::Plain, &[("sound", (1, 7, 2))]),
    turn(opt("soundCategory_music", S, UNIT, ANY), Turn::Plain, &[("music", (1, 7, 2))]),
    opt("soundCategory_record", S, UNIT, (1, 7, 2)),
    opt("soundCategory_weather", S, UNIT, (1, 7, 2)),
    opt("soundCategory_block", S, UNIT, (1, 7, 2)),
    opt("soundCategory_hostile", S, UNIT, (1, 7, 2)),
    opt("soundCategory_neutral", S, UNIT, (1, 7, 2)),
    opt("soundCategory_player", S, UNIT, (1, 7, 2)),
    opt("soundCategory_ambient", S, UNIT, (1, 7, 2)),
    opt("soundCategory_voice", S, UNIT, (1, 9, 0)),
    opt("soundCategory_ui", S, UNIT, (1, 21, 6)),
    opt("directionalAudio", S, Bool, (1, 19, 0)),
    opt("musicFrequency", S, Quoted(&["CONSTANT", "DEFAULT", "FREQUENT"]), (1, 21, 6)),
    turn(
        opt("musicToast", S, Quoted(&["never", "pause", "pause_and_toast"]), (1, 21, 6)),
        Turn::Toast,
        &[("showNowPlayingToast", (1, 21, 11))],
    ),
    opt("showSubtitles", A, Bool, (1, 9, 0)),
    opt("chatVisibility", C, One(LEVELS), (1, 3, 1)),
    opt("chatColors", C, Bool, (1, 3, 1)),
    opt("chatLinks", C, Bool, (1, 3, 1)),
    opt("chatLinksPrompt", C, Bool, (1, 3, 1)),
    opt("chatOpacity", C, UNIT, (1, 3, 1)),
    opt("chatScale", C, UNIT, (1, 5, 1)),
    opt("chatWidth", C, UNIT, (1, 5, 1)),
    opt("chatHeightFocused", C, UNIT, (1, 5, 1)),
    opt("chatHeightUnfocused", C, UNIT, (1, 5, 1)),
    opt("chatLineSpacing", C, UNIT, (1, 16, 0)),
    opt("chatDelay", C, Num(0.0, 6.0), (1, 16, 0)),
    opt("textBackgroundOpacity", C, UNIT, (1, 14, 0)),
    opt("backgroundForChatOnly", C, Bool, (1, 14, 0)),
    opt("autoSuggestions", C, Bool, (1, 13, 0)),
    opt("onlyShowSecureChat", C, Bool, (1, 19, 0)),
    opt("saveChatDrafts", C, Bool, (1, 21, 9)),
    opt("hideMatchedNames", C, Bool, (1, 16, 4)),
    gone(turn(opt("chatPreview", C, One(LEVELS), (1, 19, 0)), Turn::ChatPreview, &[]), (1, 19, 3)),
    opt("narrator", A, One(&["0", "1", "2", "3"]), (1, 12, 0)),
    opt("narratorHotkey", A, Bool, (1, 20, 2)),
    opt("highContrast", A, Bool, (1, 19, 4)),
    opt("highContrastBlockOutline", A, Bool, (1, 21, 2)),
    opt("darkMojangStudiosBackground", A, Bool, (1, 17, 0)),
    opt("notificationDisplayTime", A, Num(0.5, 10.0), (1, 19, 4)),
    opt("fovEffectScale", A, UNIT, (1, 16, 2)),
    opt("screenEffectScale", A, UNIT, (1, 16, 2)),
    opt("darknessEffectScale", A, UNIT, (1, 19, 0)),
    opt("damageTiltStrength", A, UNIT, (1, 19, 4)),
    opt("glintSpeed", A, UNIT, (1, 19, 4)),
    opt("glintStrength", A, UNIT, (1, 19, 4)),
    opt("hideLightningFlashes", A, Bool, (1, 18, 0)),
    opt("hideSplashTexts", A, Bool, (1, 20, 3)),
    opt("showAutosaveIndicator", A, Bool, (1, 18, 0)),
    opt("panoramaScrollSpeed", A, UNIT, (1, 19, 3)),
    opt("rotateWithMinecart", A, Bool, (1, 21, 2)),
    turn(opt("menuBackgroundBlurriness", A, Int(0, 10), (1, 20, 5)), Turn::Blur, &[]),
    opt("lang", L, Lang, (1, 1, 0)),
    opt("forceUnicodeFont", L, Bool, (1, 7, 2)),
    opt("japaneseGlyphVariants", L, Bool, (1, 20, 5)),
    opt("mouseSensitivity", M, UNIT, ANY),
    opt("invertYMouse", M, Bool, ANY),
    opt("invertXMouse", M, Bool, (1, 21, 9)),
    opt("discrete_mouse_scroll", M, Bool, (1, 14, 0)),
    opt("mouseWheelSensitivity", M, Num(0.01, 10.0), (1, 13, 0)),
    gone(opt("rawMouseInput", M, Bool, (1, 14, 4)), (26, 3, 0)),
    opt("allowCursorChanges", M, Bool, (1, 21, 9)),
    gone(opt("touchscreen", M, Bool, (1, 4, 4)), (26, 2, 0)),
    opt("autoJump", M, Bool, (1, 10, 0)),
    opt("toggleCrouch", M, Bool, (1, 15, 0)),
    opt("toggleSprint", M, Bool, (1, 15, 0)),
    opt("toggleAttack", M, Bool, (1, 21, 9)),
    opt("toggleUse", M, Bool, (1, 21, 9)),
    opt("sprintWindow", M, Int(0, 10), (1, 21, 9)),
    turn(opt("modelPart_cape", OptionCategory::SkinLayers, Bool, (1, 4, 2)), Turn::Plain, &[("showCape", (1, 8, 0))]),
    opt("modelPart_jacket", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    opt("modelPart_left_sleeve", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    opt("modelPart_right_sleeve", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    opt("modelPart_left_pants_leg", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    opt("modelPart_right_pants_leg", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    opt("modelPart_hat", OptionCategory::SkinLayers, Bool, (1, 8, 0)),
    // Written with quotes since 1.19; both forms are read.
    opt("mainHand", OptionCategory::SkinLayers, One(&["left", "right"]), (1, 9, 0)),
    opt("operatorItemsTab", O, Bool, (1, 19, 3)),
    opt("pauseOnLostFocus", O, Bool, ANY),
    opt("hideServerAddress", O, Bool, ANY),
    opt("realmsNotifications", O, Bool, (1, 8, 0)),
    opt("allowServerListing", O, Bool, (1, 18, 0)),
];

/// Key bindings whose first version matters: a key the game does not know is lost silently.
const BINDINGS: &[(&str, V)] = &[
    ("forward", ANY),
    ("left", ANY),
    ("back", ANY),
    ("right", ANY),
    ("jump", ANY),
    ("sneak", ANY),
    ("inventory", ANY),
    ("drop", ANY),
    ("use", ANY),
    ("attack", ANY),
    ("pickItem", ANY),
    ("chat", ANY),
    ("playerlist", ANY),
    ("command", (1, 3, 1)),
    ("sprint", (1, 7, 2)),
    ("screenshot", (1, 7, 2)),
    ("togglePerspective", (1, 7, 2)),
    ("smoothCamera", (1, 7, 2)),
    ("fullscreen", (1, 7, 3)),
    ("spectatorOutlines", (1, 8, 0)),
    ("advancements", (1, 12, 0)),
    ("saveToolbarActivator", (1, 12, 0)),
    ("loadToolbarActivator", (1, 12, 0)),
    ("quickActions", (1, 21, 6)),
    ("spectatorHotbar", (1, 21, 9)),
    ("toggleGui", (1, 21, 11)),
    ("toggleSpectatorShaderEffects", (1, 21, 11)),
    ("friends", (26, 2, 0)),
    ("swapOffhand", (1, 9, 0)),
    ("socialInteractions", (1, 16, 4)),
];

/// Bindings that changed their name: newest name first.
const RENAMED_BINDINGS: &[(&str, &str, V)] =
    &[("key_key.swapOffhand", "key_key.swapHands", (1, 16, 0)), ("key_key.otherPlayers", "key_key.socialInteractions", (26, 4, 0))];

/// Belong to one installation or one screen, or hold lists that are shared as packs.
const NEVER: &[&str] = &[
    "version",
    "resourcePacks",
    "incompatibleResourcePacks",
    "lastServer",
    "startedCleanly",
    "tutorialStep",
    "joinedFirstServer",
    "onboardAccessibility",
    "soundDevice",
    "fullscreenResolution",
    "overrideWidth",
    "overrideHeight",
    "difficulty",
    "glDebugVerbosity",
    "skipMultiplayerWarning",
    "skipRealms32bitWarning",
    "useNativeTransport",
    "syncChunkWrites",
    "telemetryOptInExtra",
    "preferredGraphicsBackend",
    "preferDXGIPresent",
    "exclusiveFullscreen",
    "macFullscreenMenuVisibility",
    "maxAnisotropyBit",
    "debugGuiScale",
    "useVbo",
    "fboEnable",
    "advancedOpengl",
];

/// LWJGL 2 numbers, used up to 1.12.2, and the names used since.
const LEGACY_KEYS: &[(i32, &str)] = &[
    (0, "unknown"),
    (1, "escape"),
    (2, "1"),
    (3, "2"),
    (4, "3"),
    (5, "4"),
    (6, "5"),
    (7, "6"),
    (8, "7"),
    (9, "8"),
    (10, "9"),
    (11, "0"),
    (12, "minus"),
    (13, "equal"),
    (14, "backspace"),
    (15, "tab"),
    (16, "q"),
    (17, "w"),
    (18, "e"),
    (19, "r"),
    (20, "t"),
    (21, "y"),
    (22, "u"),
    (23, "i"),
    (24, "o"),
    (25, "p"),
    (26, "left.bracket"),
    (27, "right.bracket"),
    (28, "enter"),
    (29, "left.control"),
    (30, "a"),
    (31, "s"),
    (32, "d"),
    (33, "f"),
    (34, "g"),
    (35, "h"),
    (36, "j"),
    (37, "k"),
    (38, "l"),
    (39, "semicolon"),
    (40, "apostrophe"),
    (41, "grave.accent"),
    (42, "left.shift"),
    (43, "backslash"),
    (44, "z"),
    (45, "x"),
    (46, "c"),
    (47, "v"),
    (48, "b"),
    (49, "n"),
    (50, "m"),
    (51, "comma"),
    (52, "period"),
    (53, "slash"),
    (54, "right.shift"),
    (55, "keypad.multiply"),
    (56, "left.alt"),
    (57, "space"),
    (58, "caps.lock"),
    (59, "f1"),
    (60, "f2"),
    (61, "f3"),
    (62, "f4"),
    (63, "f5"),
    (64, "f6"),
    (65, "f7"),
    (66, "f8"),
    (67, "f9"),
    (68, "f10"),
    (69, "num.lock"),
    (70, "scroll.lock"),
    (71, "keypad.7"),
    (72, "keypad.8"),
    (73, "keypad.9"),
    (74, "keypad.subtract"),
    (75, "keypad.4"),
    (76, "keypad.5"),
    (77, "keypad.6"),
    (78, "keypad.add"),
    (79, "keypad.1"),
    (80, "keypad.2"),
    (81, "keypad.3"),
    (82, "keypad.0"),
    (83, "keypad.decimal"),
    (87, "f11"),
    (88, "f12"),
    (100, "f13"),
    (101, "f14"),
    (102, "f15"),
    (141, "keypad.equal"),
    (156, "keypad.enter"),
    (157, "right.control"),
    (181, "keypad.divide"),
    (183, "print.screen"),
    (184, "right.alt"),
    (197, "pause"),
    (199, "home"),
    (200, "up"),
    (201, "page.up"),
    (203, "left"),
    (205, "right"),
    (207, "end"),
    (208, "down"),
    (209, "page.down"),
    (210, "insert"),
    (211, "delete"),
    (219, "left.win"),
    (220, "right.win"),
];

const NAMED_KEYS: V = (1, 13, 0);

/// `-100` or `17` to `key.mouse.left` or `key.keyboard.w`. Forge adds a modifier after a colon.
fn key_to_name(raw: &str) -> Option<String> {
    let (key, more) = raw.split_once(':').map_or((raw, None), |(k, m)| (k, Some(m)));
    let name = if let Ok(n) = key.parse::<i32>() {
        match n {
            -100 => "key.mouse.left".to_string(),
            -99 => "key.mouse.right".to_string(),
            -98 => "key.mouse.middle".to_string(),
            -97..=-85 => format!("key.mouse.{}", n + 101),
            _ => format!("key.keyboard.{}", LEGACY_KEYS.iter().find(|(k, _)| *k == n)?.1),
        }
    } else if ["key.keyboard.", "key.mouse.", "scancode."].iter().any(|p| key.strip_prefix(p).is_some_and(|r| !r.is_empty())) {
        key.to_string()
    } else {
        return None;
    };
    Some(more.map_or(name.clone(), |m| format!("{name}:{m}")))
}

fn key_to_number(name: &str) -> Option<String> {
    let (key, more) = name.split_once(':').map_or((name, None), |(k, m)| (k, Some(m)));
    let n = match key {
        "key.mouse.left" => -100,
        "key.mouse.right" => -99,
        "key.mouse.middle" => -98,
        _ => match key.strip_prefix("key.mouse.") {
            Some(b) => b.parse::<i32>().ok().filter(|b| (4..=16).contains(b))? - 101,
            None => LEGACY_KEYS.iter().find(|(_, k)| key.strip_prefix("key.keyboard.") == Some(*k))?.0,
        },
    };
    Some(more.map_or(n.to_string(), |m| format!("{n}:{m}")))
}

/// The key a line of `options.txt` stands for, by its newest name, and its category. `None` for
/// keys that are never shared.
pub fn canonical(key: &str) -> Option<(String, OptionCategory)> {
    if NEVER.contains(&key) || key.is_empty() {
        return None;
    }
    if let Some(o) = find(key) {
        return Some((o.key.to_string(), o.cat));
    }
    if is_binding(key) {
        if let Some((new, ..)) = RENAMED_BINDINGS.iter().find(|(_, old, _)| *old == key) {
            return Some((new.to_string(), OptionCategory::Keybinds));
        }
        return Some((key.to_string(), OptionCategory::Keybinds));
    }
    let cat = match key {
        k if k.starts_with("soundCategory_") => OptionCategory::Sound,
        k if k.starts_with("modelPart_") => OptionCategory::SkinLayers,
        _ => OptionCategory::Mods,
    };
    Some((key.to_string(), cat))
}

fn find(key: &str) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.key == key || o.old.iter().any(|(k, _)| *k == key))
}

fn is_binding(key: &str) -> bool {
    key.starts_with("key_")
}

/// Read a value into its newest form. `None` when it makes no sense there.
pub fn read(key: &str, raw: &str, mc: V) -> Option<String> {
    let raw = raw.trim();
    if is_binding(key) {
        return key_to_name(raw);
    }
    let Some(o) = find(key) else {
        // A key of a mod: nothing is known about it, so it travels as it is.
        return Some(raw.to_string());
    };
    let bare = raw.trim_matches('"');
    let v = match o.turn {
        Turn::Graphics => match (key, bare) {
            ("fancyGraphics", "true") | ("graphicsMode", "1") => "fancy",
            ("fancyGraphics", "false") | ("graphicsMode", "0") => "fast",
            ("graphicsMode", "2") => "fabulous",
            _ => bare,
        },
        Turn::Ao => match bare {
            "0" => "false",
            "1" | "2" => "true",
            _ => bare,
        },
        Turn::Toast => match (key, bare) {
            ("showNowPlayingToast", "true") => "pause_and_toast",
            ("showNowPlayingToast", "false") => "never",
            _ => bare,
        },
        Turn::ChatPreview if mc < (1, 19, 1) => match bare {
            "true" => "2",
            "false" => "0",
            _ => bare,
        },
        // Written as `5.0` in the first versions that had it.
        Turn::Blur => bare.strip_suffix(".0").unwrap_or(bare),
        _ => bare,
    };
    check(o.ty, v)
}

fn check(ty: Ty, v: &str) -> Option<String> {
    let ok = match ty {
        Bool => matches!(v, "true" | "false"),
        Int(a, b) => v.parse::<i64>().is_ok_and(|n| (a..=b).contains(&n)),
        Num(a, b) => v.parse::<f64>().is_ok_and(|n| (a..=b).contains(&n)),
        One(c) | Quoted(c) => c.contains(&v),
        Lang => {
            let l = v.to_ascii_lowercase();
            return ((2..=20).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).then_some(l);
        }
    };
    ok.then(|| v.to_string())
}

/// Why a setting cannot be written in a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The version of the game, or its mods, do not have this setting.
    Unknown,
    /// The version has the setting, but not this value.
    Value,
}

/// Name and value of a setting in a version of the game. `has` says whether its `options.txt`
/// already contains a key, and `current` is what is there now.
pub fn write(
    key: &str,
    value: &str,
    mc: V,
    has: impl Fn(&str) -> bool,
    current: impl Fn(&str) -> Option<String>,
) -> Result<(String, String), Refusal> {
    if is_binding(key) {
        let name = match RENAMED_BINDINGS.iter().find(|(new, ..)| *new == key) {
            Some((_, old, at)) if mc < *at => old,
            _ => key,
        };
        let id = name.trim_start_matches("key_key.");
        let known = |k: &str| {
            BINDINGS.iter().any(|(b, since)| *b == k && mc >= *since)
                || k == "otherPlayers" && mc >= (26, 4, 0)
                || k == "swapHands" && mc >= (1, 9, 0)
        };
        let hotbar = id.strip_prefix("hotbar.").is_some_and(|n| n.len() == 1) && mc >= (1, 7, 2);
        if !has(name) && !known(id) && !hotbar {
            return Err(Refusal::Unknown);
        }
        let v = if mc < NAMED_KEYS { key_to_number(value) } else { key_to_name(value) };
        return Ok((name.to_string(), v.ok_or(Refusal::Value)?));
    }
    let Some(o) = find(key) else {
        return if has(key) { Ok((key.to_string(), value.to_string())) } else { Err(Refusal::Unknown) };
    };
    if mc < o.since || mc >= o.until {
        return Err(Refusal::Unknown);
    }
    let name = o.old.iter().rev().find(|(_, until)| mc < *until).map_or(o.key, |(k, _)| *k);
    let v = check(o.ty, value).ok_or(Refusal::Value)?;
    let quoted = |v: &str| format!("\"{v}\"");
    let raw = match o.turn {
        Turn::Graphics => match (name, v.as_str()) {
            ("fancyGraphics", "fast") => "false".into(),
            ("fancyGraphics", "fancy" | "fabulous") => "true".into(),
            ("graphicsMode", "fast") => "0".into(),
            ("graphicsMode", "fancy") => "1".into(),
            ("graphicsMode", "fabulous") => "2".into(),
            ("graphicsPreset", v) => quoted(v),
            _ => return Err(Refusal::Value),
        },
        // Three levels between 1.5 and 1.19.2.
        Turn::Ao if ((1, 5, 0)..(1, 19, 3)).contains(&mc) => {
            // Keep the weaker of the two "on" levels when that is what the player had.
            let keep = current(name).filter(|c| c == "1");
            if v == "true" { keep.unwrap_or_else(|| "2".into()) } else { "0".into() }
        }
        Turn::Clouds if mc < (1, 8, 1) => match v.as_str() {
            "fast" => "true".into(),
            _ => v,
        },
        Turn::Toast if name == "showNowPlayingToast" => (v != "never").to_string(),
        Turn::ChatPreview if mc < (1, 19, 1) => (v != "0").to_string(),
        Turn::Blur if mc < (1, 21, 0) => format!("{v}.0"),
        _ => match o.ty {
            Quoted(_) => quoted(&v),
            // The game put these in quotes at some point. Follow what the file does.
            One(_) if current(name).is_some_and(|c| c.starts_with('"')) => quoted(&v),
            Lang if mc < (1, 11, 0) => match v.split_once('_') {
                Some((a, b)) => format!("{a}_{}", b.to_ascii_uppercase()),
                None => v,
            },
            _ => v,
        },
    };
    Ok((name.to_string(), raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Carry a line from one version to another.
    fn carry(line: &str, from: &str, to: &str) -> Option<String> {
        let (k, v) = line.split_once(':')?;
        let (key, _) = canonical(k)?;
        let value = read(k, v, version(from))?;
        write(&key, &value, version(to), |_| false, |_| None).ok().map(|(k, v)| format!("{k}:{v}"))
    }

    #[test]
    fn versions() {
        assert!(version("1.21.11") > version("1.21.2") && version("26.1") > version("1.21.11"));
        assert_eq!(version("1.21-rc1"), (1, 21, 0));
        assert_eq!((version("25w14a"), version("b1.7.3")), (NEWEST, NEWEST));
    }

    #[test]
    fn keys_between_old_and_new() {
        let c = |a, b, x| carry(x, a, b);
        assert_eq!(c("1.12.2", "1.21.1", "key_key.jump:57").unwrap(), "key_key.jump:key.keyboard.space");
        assert_eq!(c("1.21.1", "1.12.2", "key_key.attack:key.mouse.left").unwrap(), "key_key.attack:-100");
        assert_eq!(c("1.12.2", "1.21.1", "key_key.use:-96").unwrap(), "key_key.use:key.mouse.5");
        assert_eq!(c("1.12.2", "1.16.5", "key_key.swapHands:33").unwrap(), "key_key.swapOffhand:key.keyboard.f");
        assert_eq!(c("1.21.1", "1.12.2", "key_key.swapOffhand:key.keyboard.f").unwrap(), "key_key.swapHands:33");
        assert_eq!(c("1.12.2", "1.16.5", "key_key.jump:57:CONTROL").unwrap(), "key_key.jump:key.keyboard.space:CONTROL");
        assert_eq!(c("1.21.1", "1.8.9", "key_key.swapOffhand:key.keyboard.f"), None, "there was no off hand");
        assert_eq!(c("1.21.1", "1.12.2", "key_key.jump:key.keyboard.world.1"), None, "that key had no number");
        assert_eq!(c("1.21.1", "26.4", "key_key.socialInteractions:key.keyboard.p").unwrap(), "key_key.otherPlayers:key.keyboard.p");
        assert_eq!(c("1.21.1", "1.21.4", "key_key.jei.recipe:key.keyboard.r"), None, "a mod that is not there");
    }

    #[test]
    fn values_that_were_retyped() {
        let c = |a, b, x| carry(x, a, b);
        assert_eq!(c("1.12.2", "1.21.1", "fancyGraphics:true").unwrap(), "graphicsMode:1");
        assert_eq!(c("1.21.1", "1.21.11", "graphicsMode:2").unwrap(), "graphicsPreset:\"fabulous\"");
        assert_eq!(c("1.21.11", "1.12.2", "graphicsPreset:\"fast\"").unwrap(), "fancyGraphics:false");
        assert_eq!(c("1.21.11", "1.21.1", "graphicsPreset:\"custom\""), None);
        assert_eq!(c("1.12.2", "1.21.1", "ao:2").unwrap(), "ao:true");
        assert_eq!(c("1.21.1", "1.12.2", "ao:true").unwrap(), "ao:2");
        assert_eq!(c("1.12.2", "1.6.4", "soundCategory_master:0.5").unwrap(), "sound:0.5");
        assert_eq!(c("1.10.2", "1.21.1", "lang:es_AR").unwrap(), "lang:es_ar");
        assert_eq!(c("1.21.1", "1.10.2", "lang:es_ar").unwrap(), "lang:es_AR");
        assert_eq!(c("1.21.10", "1.21.11", "showNowPlayingToast:true").unwrap(), "musicToast:\"pause_and_toast\"");
        assert_eq!(c("1.20.6", "1.21.1", "menuBackgroundBlurriness:5.0").unwrap(), "menuBackgroundBlurriness:5");
        assert_eq!(c("1.21.1", "1.17.1", "simulationDistance:8"), None);
        assert_eq!(c("1.21.1", "1.21.4", "renderDistance:900"), None, "out of range");
        assert_eq!(c("1.21.1", "1.21.4", "version:3955"), None);
        assert_eq!(c("1.21.1", "1.21.4", "resourcePacks:[\"vanilla\"]"), None);
    }

    #[test]
    fn the_target_file_has_a_say() {
        let w = |cur: &str| write("mainHand", "left", version("1.20"), |_| true, |_| Some(cur.into())).unwrap().1;
        assert_eq!((w("\"right\"").as_str(), w("right").as_str()), ("\"left\"", "left"));
        assert_eq!(write("ao", "true", version("1.12.2"), |_| true, |_| Some("1".into())).unwrap().1, "1");
        assert_eq!(write("key_key.jei.recipe", "key.keyboard.r", version("1.21"), |_| true, |_| None).unwrap().0, "key_key.jei.recipe");
    }

    #[test]
    fn the_catalogue_is_consistent() {
        for (i, o) in OPTIONS.iter().enumerate() {
            assert!(OPTIONS[..i].iter().all(|x| x.key != o.key), "{} twice", o.key);
            assert!(!NEVER.contains(&o.key), "{}", o.key);
            assert!(o.since < o.until);
            assert!(o.old.windows(2).all(|w| w[0].1 > w[1].1), "{}: newest name first", o.key);
        }
    }
}
