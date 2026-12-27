//! `servers.dat`: the multiplayer list of an instance. Uncompressed NBT. Tags this launcher does
//! not know stay where they are.

use super::address::Address;
use crate::nbt::{Compound, Compression, List, NbtFile, Tag};
use crate::running::ensure_stopped;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use pumice_base::prelude::*;

const MAX_ICON: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerEntry {
    /// Position in the list. Changes when servers are reordered or removed.
    pub index: usize,
    pub name: String,
    /// As stored. May include properties after `?`; treat those as private.
    pub address: String,
    /// Direct Connect history, not shown in the game's list.
    pub hidden: bool,
    /// Server resource packs: true to accept, false to refuse, null to ask.
    pub accept_textures: Option<bool>,
    /// Asset address of the saved icon.
    pub icon: Option<String>,
}

/// Fields to change. Absent ones stay as they are.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerPatch {
    pub name: Option<String>,
    pub address: Option<String>,
    pub hidden: Option<bool>,
    pub accept_textures: Option<TexturePolicy>,
    /// PNG as base64, with or without `data:image/png;base64,`. Empty removes the icon.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TexturePolicy {
    Accept,
    Refuse,
    Ask,
}

fn path(ctx: &App, instance: &str) -> PathBuf {
    let p = ctx.paths.game_dir(instance).join("servers.dat");
    // Some launchers link one list into every instance. Write through the link.
    std::fs::canonicalize(&p).unwrap_or(p)
}

fn load(ctx: &App, instance: &str) -> Result<NbtFile> {
    let p = path(ctx, instance);
    match std::fs::read(&p) {
        Ok(b) if !b.is_empty() => {
            let f = NbtFile::parse(&b).with_ctx(|| "Reading servers.dat")?;
            f.compound()?;
            Ok(f)
        }
        Ok(_) => Ok(NbtFile::new(Compound::new(), Compression::None)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(NbtFile::new(Compound::new(), Compression::None)),
        Err(e) => Err(e).ctx("Reading servers.dat"),
    }
}

fn servers(f: &NbtFile) -> &[Tag] {
    f.compound().ok().and_then(|c| c.list("servers")).map_or(&[], |l| l.items())
}

fn entry(instance: &str, index: usize, c: &Compound) -> ServerEntry {
    let address = c.str("ip").unwrap_or_default();
    let version = c.str("icon").filter(|i| !i.is_empty()).map(|i| crate::nbt::store::sha1(i.as_bytes()));
    ServerEntry {
        index,
        name: c.str("name").unwrap_or_default(),
        hidden: c.bool("hidden").unwrap_or(false),
        accept_textures: c.bool("acceptTextures"),
        icon: version.map(|v| format!("{}?v={}", crate::asset_path("server-icon", &[instance, &index.to_string()]), &v[..12])),
        address,
    }
}

pub fn list(ctx: &App, instance: &str) -> Result<Vec<ServerEntry>> {
    let id = ctx.instances.find(instance)?.id.clone();
    let f = load(ctx, &id)?;
    Ok(servers(&f).iter().enumerate().filter_map(|(i, t)| Some(entry(&id, i, t.as_compound()?))).collect())
}

/// PNG bytes of a saved icon.
pub fn icon(ctx: &App, instance: &str, index: usize) -> Result<Vec<u8>> {
    let f = load(ctx, &ctx.instances.find(instance)?.id)?;
    let data = servers(&f).get(index).and_then(|t| t.as_compound()?.str("icon")).ctx("This server has no icon")?;
    decode_png(&data)
}

pub fn decode_png(base64: &str) -> Result<Vec<u8>> {
    let data: String =
        base64.trim().trim_start_matches("data:image/png;base64,").chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = BASE64_STANDARD.decode(data).map_err(|_| Error::invalid("The icon is not valid base64"))?;
    if !bytes.starts_with(b"\x89PNG") || bytes.len() > MAX_ICON {
        return Err(Error::invalid("The icon must be a small PNG image"));
    }
    Ok(bytes)
}

/// Read, change, write. Keeps the previous file as servers.dat_old, like the game.
fn edit<R>(ctx: &App, instance: &str, f: impl FnOnce(&mut List) -> Result<R>) -> Result<R> {
    ensure_stopped(ctx, instance, "the server list")?;
    let mut file = load(ctx, instance)?;
    let before = file.to_raw()?;
    let root = file.compound_mut()?;
    if root.list("servers").is_none() {
        root.set("servers", List::new(crate::nbt::TagKind::Compound));
    }
    let Some(Tag::List(l)) = root.get_mut("servers") else { return Err(Error::internal("No server list")) };
    let out = f(l)?;
    if file.to_raw()? == before {
        return Ok(out);
    }
    let p = path(ctx, instance);
    if p.is_file() {
        fsx::copy_file(&p, &p.with_file_name("servers.dat_old"))?;
    }
    file.save(&p)?;
    ctx.events.emit(Event::ServersChanged { instance: Some(instance.to_string()) });
    Ok(out)
}

fn patch(c: &mut Compound, p: &ServerPatch) -> Result<()> {
    if let Some(n) = &p.name {
        c.set("name", n.trim());
    }
    if let Some(a) = &p.address {
        Address::parse(a)?;
        c.set("ip", a.trim());
    }
    if let Some(h) = p.hidden {
        c.set("hidden", h);
    }
    match p.accept_textures {
        Some(TexturePolicy::Ask) => drop(c.remove("acceptTextures")),
        Some(t) => c.set("acceptTextures", t == TexturePolicy::Accept),
        None => {}
    }
    match p.icon.as_deref().map(str::trim) {
        Some("") => drop(c.remove("icon")),
        Some(i) => c.set("icon", BASE64_STANDARD.encode(decode_png(i)?).as_str()),
        None => {}
    }
    Ok(())
}

fn check_index(l: &List, index: usize, address: Option<&str>) -> Result<()> {
    let found = l.get(index).and_then(Tag::as_compound).map(|c| c.str("ip").unwrap_or_default());
    match (found, address) {
        (Some(a), Some(want)) if a != want => Err(moved()),
        (Some(_), _) => Ok(()),
        (None, _) => Err(Error::not_found(format!("There is no server at position {index}"))),
    }
}

fn moved() -> Error {
    Error::conflict("The server list changed in the meantime").hint("Reload it and try again.")
}

/// Add a server at `at`, or at the end. Returns its position.
pub fn add(ctx: &App, instance: &str, server: &ServerPatch, at: Option<usize>) -> Result<usize> {
    let address = server.address.as_deref().ok_or_else(|| Error::invalid("The server needs an address"))?;
    let name = server.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(address.trim());
    let mut c = Compound::new();
    c.set("name", name);
    patch(&mut c, &ServerPatch { name: None, ..server.clone() })?;
    edit(ctx, instance, |l| {
        let at = at.unwrap_or(l.len()).min(l.len());
        l.insert(at, Tag::Compound(c))?;
        Ok(at)
    })
}

/// `expected` is the address the caller believes is at `index`; a mismatch is refused.
pub fn update(ctx: &App, instance: &str, index: usize, expected: Option<&str>, p: &ServerPatch) -> Result<()> {
    edit(ctx, instance, |l| {
        check_index(l, index, expected)?;
        let c = l.get_mut(index).and_then(Tag::as_compound_mut).ok_or_else(moved)?;
        if p.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
            return Err(Error::invalid("The server needs a name"));
        }
        patch(c, p)
    })
}

pub fn remove(ctx: &App, instance: &str, index: usize, expected: Option<&str>) -> Result<()> {
    edit(ctx, instance, |l| {
        check_index(l, index, expected)?;
        l.remove(index);
        Ok(())
    })
}

/// `order[i]` is the current position of the server that goes to position `i`.
pub fn reorder(ctx: &App, instance: &str, order: &[usize]) -> Result<()> {
    edit(ctx, instance, |l| {
        let mut sorted = order.to_vec();
        sorted.sort_unstable();
        if sorted != (0..l.len()).collect::<Vec<_>>() {
            return Err(moved());
        }
        let old = l.items().to_vec();
        for (to, from) in order.iter().enumerate() {
            l.set(to, old[*from].clone())?;
        }
        Ok(())
    })
}

/// Copy servers to another instance, skipping addresses it already has. Returns how many were added.
pub fn copy(ctx: &App, from: &str, indexes: Option<&[usize]>, to: &str) -> Result<usize> {
    let source = load(ctx, from)?;
    let all = servers(&source);
    let picked: Vec<Tag> = match indexes {
        Some(ix) => ix
            .iter()
            .map(|i| all.get(*i).cloned().ok_or_else(|| Error::not_found(format!("There is no server at position {i}"))))
            .collect::<Result<_>>()?,
        None => all.iter().filter(|t| t.as_compound().is_some_and(|c| c.bool("hidden") != Some(true))).cloned().collect(),
    };
    let key = |t: &Tag| {
        let a = t.as_compound().and_then(|c| c.str("ip")).unwrap_or_default();
        Address::parse(&a).map(|a| a.public()).unwrap_or(a)
    };
    edit(ctx, to, |l| {
        let mut n = 0;
        for t in picked {
            if !l.items().iter().any(|x| key(x) == key(&t)) {
                l.push(t)?;
                n += 1;
            }
        }
        Ok(n)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::snbt;
    use crate::worlds::testing;

    const PNG: &str = "iVBORw0KGgo=";

    fn seed(ctx: &App, id: &str) {
        let Tag::Compound(c) = snbt::parse(&format!(
            r#"{{future:{{x:1}},servers:[{{name:"A",ip:"a.example",hidden:0b,acceptedCodeOfConduct:77,icon:"{PNG}"}},
               {{ip:"id@b.example:1",name:"B",acceptTextures:1b,modded:[1,2]}}]}}"#
        ))
        .unwrap() else {
            panic!()
        };
        NbtFile::new(c, Compression::None).save(&path(ctx, id)).unwrap();
    }

    #[test]
    fn unknown_fields_survive() {
        let (_d, ctx, id) = testing::app();
        seed(&ctx, &id);
        let raw = std::fs::read(path(&ctx, &id)).unwrap();
        assert_eq!(raw[0], 10, "uncompressed");
        assert_eq!(load(&ctx, &id).unwrap().to_bytes().unwrap(), raw);

        let l = list(&ctx, "Test").unwrap();
        assert_eq!((l.len(), l[0].accept_textures, l[1].accept_textures), (2, None, Some(true)));
        assert!(l[0].icon.is_some() && l[1].icon.is_none());
        assert_eq!(icon(&ctx, &id, 0).unwrap(), BASE64_STANDARD.decode(PNG).unwrap());

        update(&ctx, &id, 0, Some("a.example"), &ServerPatch { name: Some("New".into()), ..Default::default() }).unwrap();
        reorder(&ctx, &id, &[1, 0]).unwrap();
        let f = load(&ctx, &id).unwrap();
        let text = snbt::print(&f.root);
        assert!(text.contains("future:{x:1}") && text.contains("acceptedCodeOfConduct:77") && text.contains("modded:[1,2]"));
        assert_eq!(list(&ctx, &id).unwrap()[1].name, "New");
        assert!(path(&ctx, &id).with_file_name("servers.dat_old").is_file());
    }

    #[test]
    fn add_remove_copy() {
        let (_d, ctx, id) = testing::app();
        let other = testing::add_instance(&ctx, "Other", "1.8.9");
        assert!(list(&ctx, &id).unwrap().is_empty());
        let server = |a: &str| ServerPatch { address: Some(a.into()), ..Default::default() };
        assert_eq!(add(&ctx, &id, &server("one.example"), None).unwrap(), 0);
        assert_eq!(add(&ctx, &id, &server("two.example"), Some(0)).unwrap(), 0);
        assert!(add(&ctx, &id, &server("not valid"), None).is_err());
        assert!(add(&ctx, &id, &ServerPatch { icon: Some("aGk=".into()), ..server("x.y") }, None).is_err());
        assert_eq!(remove(&ctx, &id, 0, Some("one.example")).unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(copy(&ctx, &id, None, &other).unwrap(), 2);
        assert_eq!(copy(&ctx, &id, Some(&[1]), &other).unwrap(), 0);
        remove(&ctx, &id, 0, None).unwrap();
        assert_eq!(list(&ctx, &id).unwrap()[0].address, "one.example");
        assert!(reorder(&ctx, &id, &[1]).is_err());
        remove(&ctx, &id, 0, None).unwrap();
        assert!(list(&ctx, &id).unwrap().is_empty());
    }
}
