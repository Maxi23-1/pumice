//! Share codes: a whole instance in a line of text, with no server involved.
//!
//! `PMC1-` followed by base 62 in blocks of 32 bytes. The bytes are a flag, the description
//! (deflated when that is shorter), the version ids and a CRC-32. Base 62 costs 1 % over base 64 and
//! survives chat programs that turn underscores into italics.

use crate::model::*;
use crate::nbt::{self, Server};
use crate::privacy;
use crate::source::PackSource;
use crate::util::{clean_path, is_mc, matches_any};
use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};
use pumice_base::content::ContentEntry;
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_content::{manage, scan};
use std::io::{Read, Write};

const PREFIX: &str = "PMC1-";
pub const LINK: &str = "pumice://share/";
/// Page that turns a code into something to click for people without the launcher. There is none
/// yet; when there is, the code goes after `#`, which browsers never send to the server.
const WEB: Option<&str> = None;
const MAX_CODE: usize = 128 * 1024;
const MAX_TEXT: u64 = 1024 * 1024;
/// Settings files that fit in one code, before compression.
const MAX_CONFIGS: usize = 48 * 1024;

const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub provider: String,
    /// Empty where the version id is enough.
    pub project: String,
    pub version: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shared {
    pub name: String,
    pub mc_version: String,
    pub loader: Option<Loader>,
    pub memory: Option<(u32, u32)>,
    pub jvm_args: Vec<String>,
    pub color: String,
    pub icon: String,
    pub files: Vec<Ref>,
    pub configs: Vec<(String, Vec<u8>)>,
    pub servers: Vec<Server>,
}

// ---------------------------------------------------------------- base 62

/// Characters needed for `n` bytes. Grows with `n`, so the length also tells `n`.
fn chars_for(n: usize) -> usize {
    (n as f64 * 8.0 / 62f64.log2()).ceil() as usize
}

fn to_62(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 11 / 8 + 4);
    for block in bytes.chunks(32) {
        let mut n = block.to_vec();
        let mut digits = vec![0u8; chars_for(block.len())];
        for d in digits.iter_mut().rev() {
            let mut rem = 0u32;
            for b in n.iter_mut() {
                let v = rem << 8 | *b as u32;
                *b = (v / 62) as u8;
                rem = v % 62;
            }
            *d = ALPHABET[rem as usize];
        }
        out.extend(digits.into_iter().map(char::from));
    }
    out
}

fn from_62(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    for block in s.as_bytes().chunks(43) {
        let size = (1..=32).find(|n| chars_for(*n) == block.len())?;
        let mut n = vec![0u8; size];
        for c in block {
            let mut carry = ALPHABET.iter().position(|a| a == c)? as u32;
            for b in n.iter_mut().rev() {
                let v = *b as u32 * 62 + carry;
                *b = v as u8;
                carry = v >> 8;
            }
            if carry != 0 {
                return None;
            }
        }
        out.extend(n);
    }
    Some(out)
}

/// Modrinth ids are 8 characters of base 62: 48 bits.
fn pack_id(id: &str) -> Option<[u8; 6]> {
    if id.len() != 8 {
        return None;
    }
    let mut n = 0u64;
    for c in id.bytes() {
        n = n * 62 + ALPHABET.iter().position(|a| *a == c)? as u64;
    }
    n.to_be_bytes()[2..].try_into().ok()
}

fn unpack_id(b: &[u8]) -> Option<String> {
    let mut n = b.iter().fold(0u64, |n, b| n << 8 | *b as u64);
    let mut out = [0u8; 8];
    for c in out.iter_mut().rev() {
        *c = ALPHABET[(n % 62) as usize];
        n /= 62;
    }
    (n == 0).then(|| String::from_utf8_lossy(&out).into_owned())
}

// ---------------------------------------------------------------- the bytes

struct Out(Vec<u8>);

impl Out {
    fn num(&mut self, mut n: u64) {
        while n >= 0x80 {
            self.0.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.0.push(n as u8);
    }
    fn bytes(&mut self, b: &[u8]) {
        self.num(b.len() as u64);
        self.0.extend(b);
    }
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
}

struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn num(&mut self) -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..63).step_by(7) {
            let b = self.take(1)?[0];
            n |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Some(n);
            }
        }
        None
    }
    /// A count of things that take at least one byte each, which bounds what is allocated.
    fn count(&mut self) -> Option<usize> {
        let n = usize::try_from(self.num()?).ok()?;
        (n <= self.0.len()).then_some(n)
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.num()?).ok()?;
        self.take(n)
    }
    fn str(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?.to_vec()).ok()
    }
}

const LOADERS: [LoaderKind; 5] = [LoaderKind::Fabric, LoaderKind::Quilt, LoaderKind::Forge, LoaderKind::Neoforge, LoaderKind::Optifine];

pub fn encode(s: &Shared) -> Result<String> {
    let mut files = s.files.clone();
    files.sort_by(|a, b| (&a.provider, &a.version, &a.project).cmp(&(&b.provider, &b.version, &b.project)));
    let short = |f: &Ref| f.provider == "modrinth" && pack_id(&f.version).is_some();
    let number = |f: &Ref| f.provider == "curseforge" && f.version.parse::<u32>().is_ok();
    let (modrinth, rest): (Vec<_>, Vec<_>) = files.into_iter().partition(short);
    let (curse, other): (Vec<_>, Vec<_>) = rest.into_iter().partition(number);

    let mut t = Out(vec![]);
    t.str(&s.name);
    t.str(&s.mc_version);
    match &s.loader {
        Some(l) => {
            t.num(LOADERS.iter().position(|k| *k == l.kind).map_or(0, |i| i as u64 + 1));
            t.str(&l.version);
        }
        None => t.num(0),
    }
    // The minimum is a detail; the maximum is worth two bytes.
    let (min, max) = s.memory.unwrap_or((0, 0));
    t.num(min as u64);
    t.num(max as u64);
    t.num(s.jvm_args.len() as u64);
    s.jvm_args.iter().for_each(|a| t.str(a));
    t.str(&s.color);
    t.str(&s.icon);
    t.num(modrinth.len() as u64);
    t.num(curse.len() as u64);
    t.num(other.len() as u64);
    for f in &other {
        t.str(&f.provider);
        t.str(&f.project);
        t.str(&f.version);
    }
    let off: Vec<usize> = modrinth.iter().chain(&curse).chain(&other).enumerate().filter(|(_, f)| !f.enabled).map(|(i, _)| i).collect();
    t.num(off.len() as u64);
    off.iter().for_each(|i| t.num(*i as u64));
    t.num(s.configs.len() as u64);
    for (p, b) in &s.configs {
        t.str(p);
        t.bytes(b);
    }
    t.num(s.servers.len() as u64);
    for x in &s.servers {
        t.str(&x.name);
        t.str(&x.address);
    }

    let mut deflated = DeflateEncoder::new(vec![], Compression::best());
    deflated.write_all(&t.0)?;
    let deflated = deflated.finish()?;
    let small = deflated.len() < t.0.len();
    let mut out = Out(vec![small as u8]);
    out.bytes(if small { &deflated } else { &t.0 });
    // Ids are as good as random, so they stay out of the compressor.
    for f in &modrinth {
        out.0.extend(pack_id(&f.version).unwrap_or_default());
    }
    for f in &curse {
        out.num(f.version.parse().unwrap_or(0));
    }
    let mut crc = Crc::new();
    crc.update(&out.0);
    out.0.extend(crc.sum().to_be_bytes());
    let code = format!("{PREFIX}{}", to_62(&out.0));
    if code.len() > MAX_CODE {
        return Err(Error::invalid("There is too much in this instance for a code").hint("Export a file instead."));
    }
    Ok(code)
}

fn damaged() -> Error {
    Error::corrupt("The code is incomplete or has a typing mistake")
        .key("error.share.damaged")
        .hint("Copy it again, from the first letter to the last.")
}

pub fn decode(code: &str) -> Result<Shared> {
    if code.len() > MAX_CODE * 2 {
        return Err(Error::invalid("The code is too long to be real"));
    }
    // Chat programs add line breaks, quotes and spaces.
    let clean: String = code.chars().filter(|c| !c.is_whitespace() && !"`\"'<>*".contains(*c)).collect();
    let body = clean.rsplit(['/', '#']).next().unwrap_or(&clean);
    let Some(body) = body.strip_prefix(PREFIX) else {
        let newer = body.strip_prefix("PMC").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        return Err(if newer {
            Error::unsupported("This code was made by a newer version of the launcher").hint("Update the launcher.")
        } else {
            Error::invalid("That is not a share code").hint("Codes start with PMC1-.")
        });
    };
    let bytes = from_62(body).ok_or_else(damaged)?;
    let (data, sum) = bytes.split_last_chunk::<4>().ok_or_else(damaged)?;
    let mut crc = Crc::new();
    crc.update(data);
    if crc.sum().to_be_bytes() != *sum {
        return Err(damaged());
    }
    parse(data)?.ok_or_else(damaged)
}

fn parse(data: &[u8]) -> Result<Option<Shared>> {
    let mut outer = In(data);
    let Some((flag, text)) = outer.take(1).map(|b| b[0]).zip(outer.bytes()) else { return Ok(None) };
    let text = match flag {
        0 => text.to_vec(),
        1 => {
            let mut out = vec![];
            DeflateDecoder::new(text).take(MAX_TEXT + 1).read_to_end(&mut out).map_err(|_| damaged())?;
            if out.len() as u64 > MAX_TEXT {
                return Err(Error::corrupt("The code unpacks to an absurd size"));
            }
            out
        }
        _ => return Ok(None),
    };
    Ok(fields(&mut In(&text), &mut outer))
}

fn fields(t: &mut In, ids: &mut In) -> Option<Shared> {
    let mut s = Shared { name: t.str()?, mc_version: t.str()?, ..Default::default() };
    s.loader = match t.num()? {
        0 => None,
        n => Some(Loader { kind: *LOADERS.get(n as usize - 1)?, version: t.str()? }),
    };
    let (min, max) = (u32::try_from(t.num()?).ok()?, u32::try_from(t.num()?).ok()?);
    s.memory = (max > 0 && min <= max).then_some((min, max));
    s.jvm_args = (0..t.count()?).map(|_| t.str()).collect::<Option<_>>()?;
    s.color = t.str()?;
    s.icon = t.str()?;
    let (modrinth, curse, other) = (usize::try_from(t.num()?).ok()?, usize::try_from(t.num()?).ok()?, t.count()?);
    if modrinth.checked_mul(6)? > ids.0.len() || curse > ids.0.len() {
        return None;
    }
    let new = |provider: &str, version: String| Ref { provider: provider.into(), project: String::new(), version, enabled: true };
    for _ in 0..modrinth {
        s.files.push(new("modrinth", unpack_id(ids.take(6)?)?));
    }
    for _ in 0..curse {
        s.files.push(new("curseforge", ids.num()?.to_string()));
    }
    for _ in 0..other {
        s.files.push(Ref { provider: t.str()?, project: t.str()?, version: t.str()?, enabled: true });
    }
    for _ in 0..t.count()? {
        s.files.get_mut(usize::try_from(t.num()?).ok()?)?.enabled = false;
    }
    s.configs = (0..t.count()?).map(|_| Some((t.str()?, t.bytes()?.to_vec()))).collect::<Option<_>>()?;
    s.servers = (0..t.count()?).map(|_| Some(Server { name: t.str()?, address: t.str()? })).collect::<Option<_>>()?;
    Some(s)
}

impl Shared {
    pub fn into_pack(self) -> Result<Pack> {
        let mut p = Pack::new(PackFormat::Share, if self.name.trim().is_empty() { "Shared instance".into() } else { self.name });
        p.link.provider = "share".into();
        if self.mc_version.is_empty() {
            return Err(damaged());
        }
        (p.mc_version, p.loader) = (self.mc_version, self.loader);
        let (kept, refused) = privacy::safe_jvm_args(&self.jvm_args);
        p.warnings.extend(crate::formats::mmc::left_out(&refused));
        p.setup.memory = self.memory;
        p.setup.jvm_args = kept;
        p.setup.look.color = Some(self.color).filter(|c| crate::formats::manifest::is_color(c));
        p.setup.look.icon = Some(self.icon).filter(|i| i.starts_with("block:") || i.starts_with("https://"));
        for r in self.files {
            let mut f = PackFile::new(String::new()).with_origin(&r.provider, &r.project, &r.version);
            (f.name, f.enabled) = (r.version, r.enabled);
            p.files.push(f);
        }
        for (path, bytes) in self.configs {
            let mut f = PackFile::new(clean_path(&path)?);
            f.inline = Some(bytes);
            p.files.push(f);
        }
        if !self.servers.is_empty() {
            let mut f = PackFile::new("servers.dat".into());
            f.inline = Some(nbt::write_servers(&self.servers));
            p.files.push(f);
        }
        crate::formats::check(&p)?;
        Ok(p)
    }
}

// ---------------------------------------------------------------- share.create, share.inspect

/// What goes along with the mods. Everything here is off unless asked for.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct ShareInclude {
    /// Video, sound and other options of the game, without anything about this computer.
    pub options: bool,
    pub keybinds: bool,
    /// Names and addresses of the server list. Invitation codes in addresses are removed.
    pub servers: bool,
    /// Icon and colour.
    pub look: bool,
    /// Memory and Java arguments.
    pub settings: bool,
    /// Settings files of mods, as paths or globs, for example `config/sodium-options.json`.
    pub configs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateShareParams {
    pub instance: String,
    #[serde(default)]
    pub include: ShareInclude,
    /// Look up files of unknown origin first. Needs the network.
    #[serde(default = "yes")]
    pub identify: bool,
}

pub fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutReason {
    /// No catalogue has this file, so nobody else can download it.
    NotPublic,
    /// Its licence does not say that others may share it.
    Licence,
    /// It holds, or may hold, a login.
    Private,
    TooLarge,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub path: String,
    pub name: String,
    pub reason: LeftOutReason,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareCode {
    pub code: String,
    pub link: String,
    pub web_link: Option<String>,
    /// Characters of the code. Up to about 1500 still makes a QR code that phones read easily.
    pub length: u32,
    /// Mods and packs in the code.
    pub included: u32,
    pub not_included: Vec<LeftOut>,
}

/// Lines of `options.txt` that are about this computer or this player.
const OWN_OPTIONS: &[&str] = &[
    "lastServer",
    "resourcePacks",
    "incompatibleResourcePacks",
    "soundDevice",
    "fullscreenResolution",
    "overrideWidth",
    "overrideHeight",
    "fullscreen",
    "glDebugVerbosity",
    "tutorialStep",
    "skipMultiplayerWarning",
    "skipRealms32bitWarning",
    "joinedFirstServer",
    "onboardAccessibility",
    "telemetryOptInExtra",
    "realmsNotifications",
    "lang",
    "hideBundleTutorial",
    "startedCleanly",
    "preferredGraphicsBackend",
];

/// The part of `options.txt` worth sharing.
pub fn filter_options(text: &str, options: bool, keybinds: bool) -> String {
    text.lines()
        .filter(|l| {
            let name = l.split(':').next().unwrap_or("");
            // The version tells the game how to upgrade the other lines.
            name == "version" || if name.starts_with("key_") { keybinds } else { options && !OWN_OPTIONS.contains(&name) }
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

pub async fn identify(ctx: &Ctx, inst: &Instance) -> Vec<ContentEntry> {
    if let Err(e) = manage::identify_now(ctx, inst, &[], &TaskCtx::silent()).await {
        tracing::info!("could not look up files: {e}");
    }
    scan::scan(ctx, &inst.id).await.map(|l| l.entries).unwrap_or_default()
}

pub async fn create(ctx: &Ctx, p: CreateShareParams) -> Result<ShareCode> {
    let inst = ctx.instances.find(&p.instance)?;
    let mut entries = scan::scan(ctx, &inst.id).await?.entries;
    if p.identify && entries.iter().any(|e| e.origin.is_none()) {
        entries = identify(ctx, &inst).await;
    }
    let mut s = Shared { name: inst.name.clone(), mc_version: inst.mc_version.clone(), loader: inst.loader.clone(), ..Default::default() };
    if !is_mc(&s.mc_version) && s.mc_version.is_empty() {
        return Err(Error::invalid("The instance has no Minecraft version yet"));
    }
    let mut not_included = vec![];
    for e in entries {
        match e.origin {
            Some(o) => s.files.push(Ref {
                project: if o.provider == "modrinth" || o.provider == "curseforge" { String::new() } else { o.project_id },
                provider: o.provider,
                version: o.version_id,
                enabled: e.enabled,
            }),
            None => not_included.push(LeftOut { path: e.path, name: e.name, reason: LeftOutReason::NotPublic }),
        }
    }
    let i = &p.include;
    if i.settings {
        if let Some(MemoryChoice::Fixed { min_mb, max_mb }) = inst.overrides.memory {
            s.memory = Some((min_mb, max_mb));
        }
        s.jvm_args = privacy::safe_jvm_args(inst.overrides.jvm_args.iter().flatten()).0;
    }
    if i.look {
        s.color = inst.look.color.clone().unwrap_or_default();
        // A picture on this computer cannot go into a line of text.
        s.icon = inst.look.icon.clone().filter(|i| i.starts_with("block:") || i.starts_with("https://")).unwrap_or_default();
    }
    let (game, include) = (ctx.paths.game_dir(&inst.id), i.clone());
    let (configs, servers, private) = fsx::blocking(move || small_files(&game, &include)).await?;
    (s.configs, s.servers) = (configs, servers);
    not_included.extend(private);
    let code = encode(&s)?;
    Ok(ShareCode {
        link: format!("{LINK}{code}"),
        web_link: WEB.map(|w| format!("{w}#{code}")),
        length: code.len() as u32,
        included: s.files.len() as u32,
        not_included,
        code,
    })
}

type Small = (Vec<(String, Vec<u8>)>, Vec<Server>, Vec<LeftOut>);

/// Options, servers and settings files, with everything private left behind.
pub fn small_files(game: &Path, i: &ShareInclude) -> Result<Small> {
    let (mut configs, mut left) = (vec![], vec![]);
    if (i.options || i.keybinds)
        && let Ok(text) = std::fs::read_to_string(game.join("options.txt"))
    {
        configs.push(("options.txt".to_string(), filter_options(&text, i.options, i.keybinds).into_bytes()));
    }
    let mut servers = vec![];
    if i.servers
        && let Ok(b) = std::fs::read(game.join("servers.dat"))
    {
        servers = nbt::read_servers(&b);
        servers.iter_mut().for_each(|s| s.address = nbt::public_address(&s.address));
        servers.retain(|s| !s.address.is_empty());
    }
    if !i.configs.is_empty() {
        let mut total = 0;
        for (path, disk) in crate::export::plain_files(game)? {
            if !matches_any(&i.configs, &path) || path == "options.txt" || path == "servers.dat" {
                continue;
            }
            let leave = |reason| LeftOut { name: path.rsplit('/').next().unwrap_or(&path).to_string(), path: path.clone(), reason };
            if std::fs::metadata(&disk)?.len() > MAX_CONFIGS as u64 {
                left.push(leave(LeftOutReason::TooLarge));
                continue;
            }
            if privacy::is_credential(&path) {
                left.push(leave(LeftOutReason::Private));
                continue;
            }
            let bytes = std::fs::read(&disk)?;
            if privacy::risks_in(&path, &bytes).iter().any(|r| *r != privacy::PrivacyRisk::ServerAddress) {
                left.push(leave(LeftOutReason::Private));
                continue;
            }
            total += bytes.len();
            if total > MAX_CONFIGS {
                return Err(
                    Error::invalid("Those settings files are too large for a code").hint("Choose fewer files, or export a file instead.")
                );
            }
            configs.push((path, bytes));
        }
    }
    Ok((configs, servers, left))
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CodeParams {
    /// The code, or a link with one.
    pub code: String,
}

pub async fn inspect(ctx: &Ctx, p: CodeParams) -> Result<crate::packs::PackInfo> {
    crate::packs::inspect(ctx, PackSource { code: Some(p.code), ..Default::default() }).await
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A stand-in for a random Modrinth id.
    pub fn fake_id(seed: u64) -> String {
        let mut n = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        (0..8)
            .map(|_| {
                let c = ALPHABET[(n % 62) as usize] as char;
                n /= 62;
                c
            })
            .collect()
    }

    fn sample(mods: usize) -> Shared {
        Shared {
            name: "Friday night pack".into(),
            mc_version: "1.21.1".into(),
            loader: Some(Loader { kind: LoaderKind::Fabric, version: "0.16.14".into() }),
            files: (0..mods)
                .map(|i| Ref { provider: "modrinth".into(), project: String::new(), version: fake_id(i as u64 + 1), enabled: i % 9 != 0 })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn base62_every_length() {
        for n in 0..=100usize {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8 | 0x80).collect();
            assert_eq!(from_62(&to_62(&b)).unwrap(), b);
            assert_eq!(from_62(&to_62(&vec![0xff; n])).unwrap(), vec![0xff; n]);
        }
        assert!(from_62("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_none(), "larger than the block it stands for");
        assert_eq!(unpack_id(&pack_id("AANobbMI").unwrap()).unwrap(), "AANobbMI");
        assert_eq!(unpack_id(&pack_id("zzzzzzzz").unwrap()).unwrap(), "zzzzzzzz");
    }

    #[test]
    fn round_trip() {
        let mut s = sample(5);
        s.files.push(Ref { provider: "curseforge".into(), project: String::new(), version: "9882346".into(), enabled: false });
        s.files.push(Ref { provider: "hangar".into(), project: "p".into(), version: "v".into(), enabled: true });
        s.configs = vec![("config/a.toml".into(), b"a = 1\n".repeat(200))];
        s.servers = vec![Server { name: "S".into(), address: "play.example.org".into() }];
        (s.memory, s.color, s.icon, s.jvm_args) = (Some((512, 6144)), "#ff8800".into(), "block:furnace".into(), vec!["-XX:+UseZGC".into()]);
        let code = encode(&s).unwrap();
        let mut back = decode(&code).unwrap();
        let sort = |s: &mut Shared| s.files.sort_by(|a, b| a.version.cmp(&b.version));
        sort(&mut back);
        sort(&mut s);
        assert_eq!(back, s);
        assert_eq!(encode(&back).unwrap(), code, "the order of the mods does not matter");
        let messy = format!(" `{LINK}{}\n{}` ", &code[..20], &code[20..]);
        assert_eq!(decode(&messy).unwrap().name, s.name);
        assert!(code[5..].bytes().all(|b| b.is_ascii_alphanumeric()));
    }

    #[test]
    fn forty_mods_fit_in_a_message() {
        // Loader, name and one mod in nine switched off included.
        let lengths = [10, 40, 100].map(|n| encode(&sample(n)).unwrap().len());
        assert_eq!(lengths, [156, 402, 895]);
    }

    #[test]
    fn damage_is_noticed() {
        let code = encode(&sample(12)).unwrap();
        for i in 5..code.len() {
            let mut b = code.clone().into_bytes();
            b[i] = if b[i] == b'a' { b'b' } else { b'a' };
            assert!(decode(std::str::from_utf8(&b).unwrap()).is_err(), "changed character {i}");
            assert!(decode(&code[..i]).is_err(), "cut at {i}");
        }
        assert_eq!(decode("PMC2-abc").unwrap_err().code, ErrorCode::Unsupported);
        assert_eq!(decode("hello").unwrap_err().code, ErrorCode::InvalidInput);
        // A valid checksum over nonsense must not get far either.
        for junk in [vec![], vec![0], vec![1, 2, 3], vec![0, 5, 200, 200, 200, 200, 200], vec![0xff; 60]] {
            let mut crc = Crc::new();
            crc.update(&junk);
            let mut all = junk.clone();
            all.extend(crc.sum().to_be_bytes());
            assert!(decode(&format!("{PREFIX}{}", to_62(&all))).is_err());
        }
    }

    #[test]
    fn hostile_code() {
        let mut s = sample(1);
        s.configs = vec![("../../evil".into(), vec![1])];
        assert!(decode(&encode(&s).unwrap()).unwrap().into_pack().is_err());
        s.configs = vec![("config/bomb".into(), vec![0; 2 << 20])];
        assert!(decode(&encode(&s).unwrap()).is_err(), "more than a megabyte");
        (s.configs, s.jvm_args) = (vec![], vec!["-javaagent:x".into()]);
        let p = decode(&encode(&s).unwrap()).unwrap().into_pack().unwrap();
        assert!(p.setup.jvm_args.is_empty() && !p.warnings.is_empty());
    }

    #[test]
    fn options_are_filtered() {
        let text = "version:3955\nfov:0.5\nlastServer:secret.example\nkey_key.jump:key.keyboard.space\nfullscreen:true\n";
        assert_eq!(filter_options(text, true, false), "version:3955\nfov:0.5\n");
        assert_eq!(filter_options(text, false, true), "version:3955\nkey_key.jump:key.keyboard.space\n");
    }
}
