//! OptiFine, from a file the user downloaded.
//!
//! Its terms forbid redistribution, so Pumice never downloads or shares it. Patching the user's
//! own copy of the game on the user's own computer is private use, which they allow.

use crate::meta::model::VersionJson;
use pumice_base::prelude::*;
use pumice_base::zipx;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptiFineJar {
    pub mc: String,
    /// For example `HD_U_J3`.
    pub edition: String,
    has_patcher: bool,
    has_tweaker: bool,
    /// `(file inside the jar, version)` of the launchwrapper it brings.
    launchwrapper: Option<(String, String)>,
}

pub fn inspect(path: &Path) -> Result<OptiFineJar> {
    let not = || {
        Error::invalid("This file is not OptiFine").hint("Download the jar from optifine.net and choose that file, without unpacking it.")
    };
    let mut zip = zipx::open(path).map_err(|_| not())?;
    let has = |zip: &mut zipx::FileArchive, n: &str| zip.index_for_name(n).is_some();
    let has_patcher = has(&mut zip, "optifine/Patcher.class");
    let has_tweaker = has(&mut zip, "optifine/OptiFineTweaker.class");
    let mut title = None;
    for class in [
        "net/optifine/Config.class",
        "Config.class",
        "notch/net/optifine/Config.class",
        "srg/net/optifine/Config.class",
        "optifine/Installer.class",
    ] {
        if let Some(b) = zipx::read_entry(&mut zip, class)? {
            title = find_title(&b);
            if title.is_some() {
                break;
            }
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let title = title.or_else(|| find_title(name.trim_end_matches(".jar").as_bytes())).ok_or_else(not)?;
    let (mc, edition) = title.strip_prefix("OptiFine_").and_then(|t| t.split_once('_')).ok_or_else(not)?;

    let launchwrapper = match zipx::read_entry(&mut zip, "launchwrapper-of.txt")? {
        Some(v) => {
            let v = String::from_utf8_lossy(&v).trim().to_string();
            let safe = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
            safe.then(|| (format!("launchwrapper-of-{v}.jar"), v))
        }
        None if has(&mut zip, "launchwrapper-2.0.jar") => Some(("launchwrapper-2.0.jar".into(), "2.0".into())),
        None => None,
    };
    Ok(OptiFineJar { mc: mc.into(), edition: edition.into(), has_patcher, has_tweaker, launchwrapper })
}

/// The build name is a string constant, stored as plain bytes in the class file.
fn find_title(bytes: &[u8]) -> Option<String> {
    let key = b"OptiFine_";
    let at = bytes.windows(key.len() + 1).position(|w| w.starts_with(key) && w[key.len()].is_ascii_digit())?;
    let end = bytes[at..].iter().position(|b| !(b.is_ascii_alphanumeric() || b"_.-".contains(b))).map_or(bytes.len(), |n| at + n);
    let s = String::from_utf8_lossy(&bytes[at..end]).into_owned();
    s["OptiFine_".len()..].contains('_').then_some(s)
}

/// Patch the client into a library and return the version file that uses it.
pub async fn prepare(ctx: &Ctx, jar: &Path, mc: &str, client_jar: &Path, java: &Path, task: &TaskCtx) -> Result<VersionJson> {
    let file = jar.to_path_buf();
    let info = fsx::blocking(move || inspect(&file)).await?;
    if info.mc != mc {
        return Err(Error::invalid(format!("This OptiFine is for Minecraft {}, not {mc}", info.mc)));
    }
    if !info.has_tweaker {
        return Err(Error::unsupported(format!("OptiFine for Minecraft {mc} is too old to run on its own")));
    }
    let version = format!("{mc}_{}", info.edition);
    let libraries = ctx.paths.libraries();
    let out = fsx::safe_join(&libraries, &format!("optifine/OptiFine/{version}/OptiFine-{version}.jar"))?;
    let tmp = out.with_extension("jar.tmp");
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    if info.has_patcher {
        task.stage(text!("game.stage.optifine", "Patching the game with OptiFine"));
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let args = ["-cp".to_string(), s(jar), "optifine.Patcher".into(), s(client_jar), s(jar), s(&tmp)];
        super::processors::run_java(java, &args, &ctx.paths.tmp(), task).await.map_err(|e| e.context("Installing OptiFine"))?;
        if !tmp.is_file() {
            return Err(Error::external("OptiFine did not produce a patched game"));
        }
    } else {
        std::fs::copy(jar, &tmp)?;
    }
    fsx::rename_retry(&tmp, &out)?;

    let local = |name: String| json!({ "name": name, "downloads": { "artifact": { "url": "" } } });
    let mut libs = vec![local(format!("optifine:OptiFine:{version}"))];
    match info.launchwrapper {
        Some((entry, v)) => {
            let bytes = zipx::read_entry(&mut zipx::open(jar)?, &entry)?.ctx("This OptiFine file is incomplete")?;
            fsx::write_atomic(&fsx::safe_join(&libraries, &format!("optifine/launchwrapper-of/{v}/launchwrapper-of-{v}.jar"))?, &bytes)?;
            libs.push(local(format!("optifine:launchwrapper-of:{v}")));
        }
        None => libs.push(json!({ "name": "net.minecraft:launchwrapper:1.12" })),
    }
    Ok(serde_json::from_value(json!({
        "id": format!("{mc}-OptiFine_{}", info.edition),
        "mainClass": "net.minecraft.launchwrapper.Launch",
        "arguments": { "game": ["--tweakClass", "optifine.OptiFineTweaker"] },
        "libraries": libs,
    }))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jar(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let p = dir.join(name);
        let mut w = zipx::Writer::create(&p).unwrap();
        for (n, b) in entries {
            w.add_bytes(n, b).unwrap();
        }
        w.finish().unwrap();
        p
    }

    #[test]
    fn recognises_the_file() {
        let d = tempfile::tempdir().unwrap();
        let class = b"\xca\xfe\xba\xbe\x01\x00\x18OptiFine_1.20.1_HD_U_I6\x07\x00";
        let p = jar(
            d.path(),
            "renamed.jar",
            &[
                ("notch/net/optifine/Config.class", class),
                ("optifine/Patcher.class", b"x"),
                ("optifine/OptiFineTweaker.class", b"x"),
                ("launchwrapper-of.txt", b"2.3\n"),
            ],
        );
        let i = inspect(&p).unwrap();
        assert_eq!((i.mc.as_str(), i.edition.as_str(), i.has_patcher), ("1.20.1", "HD_U_I6", true));
        assert_eq!(i.launchwrapper, Some(("launchwrapper-of-2.3.jar".into(), "2.3".into())));

        let p = jar(d.path(), "preview_OptiFine_1.21.4_HD_U_J3_pre9.jar", &[("optifine/OptiFineTweaker.class", b"x")]);
        assert_eq!(inspect(&p).unwrap().edition, "HD_U_J3_pre9");
        let p = jar(d.path(), "sodium.jar", &[("fabric.mod.json", b"{}")]);
        assert!(inspect(&p).is_err());
    }
}
