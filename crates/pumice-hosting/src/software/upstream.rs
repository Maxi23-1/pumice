//! Finished server files, each from the download interface of its own project.
//!
//! Every source answers the same two questions: which Minecraft versions exist, and which builds a
//! version has. Indexes that keep copies of everybody's files are not used: a copy is one more place
//! where a file can be changed, and Mojang does not allow it.

use super::{BuildChannel, ServerBuild, TTL, checked, is_release, no_build};
use crate::model::Software;
use pumice_base::chrono::DateTime;
use pumice_base::net::Hash;
use pumice_base::prelude::*;
use pumice_game::platform::compare_dotted;
use std::cmp::Ordering;

const FILL: &str = "https://fill.papermc.io/v3/projects";
const PURPUR: &str = "https://api.purpurmc.org/v2/purpur";
const LEAF: &str = "https://api.github.com/repos/Winds-Studio/Leaf/releases?per_page=100";
const ARCLIGHT: &str = "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100";
const PUFFERFISH: &str = "https://ci.pufferfish.host";
const DIVINE: &str = "https://api.bxteam.org/v2/projects/divinemc";
const LEAVES: &str = "https://api.leavesmc.org/v2/projects/leaves";
const CANVAS: &str = "https://canvasmc.io/api/v2/builds?project=canvas";
const MOHIST: &str = "https://api.mohistmc.com/project";
const SPONGE: &str = "https://dl-api.spongepowered.org/v2/groups/org.spongepowered/artifacts";
/// Sponge publishes several builds a day for years.
const SPONGE_BUILDS: usize = 40;

/// A build and where its file is.
#[derive(Debug, Clone)]
pub struct Artifact {
    pub build: ServerBuild,
    pub url: String,
    pub size: Option<u64>,
    /// `None` when the project publishes none. The connection is still encrypted.
    pub hash: Option<Hash>,
}

fn time(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|d| d.timestamp_millis()))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string).or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn sha256(v: &Value) -> Option<Hash> {
    let s = v.as_str()?;
    let s = s.strip_prefix("sha256:").unwrap_or(s);
    (s.len() == 64).then(|| Hash::Sha256(s.to_string()))
}

fn channel(name: &str) -> BuildChannel {
    match name.to_ascii_lowercase().as_str() {
        "alpha" | "experimental" => BuildChannel::Alpha,
        "beta" => BuildChannel::Beta,
        _ => BuildChannel::Stable,
    }
}

fn artifact(id: String, at: Option<i64>, channel: BuildChannel, url: String) -> Artifact {
    Artifact { build: ServerBuild { id, released_at: at, channel, recommended: false, loader: None }, url, size: None, hash: None }
}

/// "There is nothing" is an answer, not a failure.
async fn json(ctx: &Ctx, url: &str) -> Result<Value> {
    match ctx.net.get_json_cached(url, TTL).await {
        Err(e) if e.code == ErrorCode::NotFound => Ok(Value::Null),
        r => r,
    }
}

fn fill_project(s: Software) -> &'static str {
    if s == Software::Folia { "folia" } else { "paper" }
}

/// Name of a project of MohistMC or Sponge.
fn project(s: Software) -> &'static str {
    match s {
        Software::Youer => "youer",
        Software::Mohist => "mohist",
        Software::SpongeNeo => "spongeneo",
        Software::SpongeForge => "spongeforge",
        _ => "spongevanilla",
    }
}

/// Versions of the game that have files, in no particular order.
pub async fn versions(ctx: &Ctx, s: Software) -> Result<Vec<String>> {
    Ok(match s {
        Software::Paper | Software::Folia => {
            let v = json(ctx, &format!("{FILL}/{}", fill_project(s))).await?;
            v["versions"].as_object().into_iter().flat_map(|m| m.values()).flat_map(list).filter_map(text).collect()
        }
        Software::Purpur => list(&json(ctx, PURPUR).await?["versions"]).iter().filter_map(text).collect(),
        Software::Leaves => list(&json(ctx, LEAVES).await?["versions"]).iter().filter_map(text).collect(),
        Software::Divinemc => list(&json(ctx, DIVINE).await?["versions"]).iter().filter_map(text).collect(),
        Software::Leaf => all_of(leaf(&json(ctx, LEAF).await?)),
        Software::Canvas => all_of(canvas(&json(ctx, CANVAS).await?)),
        Software::ArclightForge | Software::ArclightNeoforge | Software::ArclightFabric => all_of(arclight(&json(ctx, ARCLIGHT).await?, s)),
        Software::Pufferfish => all_of(pufferfish(ctx).await?),
        Software::Mohist | Software::Youer => {
            let v = json(ctx, &format!("{MOHIST}/{}/versions", project(s))).await?;
            let names: Vec<String> = list(&v).iter().filter_map(|x| text(&x["name"])).collect();
            // Some versions are announced and have no files yet.
            let have = futures_util::future::join_all(names.iter().map(|mc| artifacts(ctx, s, mc))).await;
            names.into_iter().zip(have).filter(|(_, a)| a.as_ref().is_ok_and(|a| !a.is_empty())).map(|(n, _)| n).collect()
        }
        Software::SpongeVanilla | Software::SpongeForge | Software::SpongeNeo => {
            let v = json(ctx, &format!("{SPONGE}/{}", project(s))).await?;
            let ids = list(&v["tags"]["minecraft"]).iter().filter_map(text);
            // Before 1.16 everything was different: the file, the way to start it and the plugins.
            ids.filter(|v| is_release(v) && compare_dotted(v, "1.16.5") != Ordering::Less).collect()
        }
        _ => vec![],
    })
}

fn all_of(v: Vec<(String, Artifact)>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (mc, _) in v {
        if !out.contains(&mc) {
            out.push(mc);
        }
    }
    out
}

/// Builds for one version, newest first. Empty when there is none.
pub async fn artifacts(ctx: &Ctx, s: Software, mc: &str) -> Result<Vec<Artifact>> {
    let mc = checked(mc)?;
    let only = |v: Vec<(String, Artifact)>| v.into_iter().filter(|(m, _)| m == mc).map(|(_, a)| a).collect::<Vec<_>>();
    let mut out = match s {
        Software::Paper | Software::Folia => fill(&json(ctx, &format!("{FILL}/{}/versions/{mc}/builds", fill_project(s))).await?),
        Software::Purpur => purpur(&json(ctx, &format!("{PURPUR}/{mc}?detailed=true")).await?, mc),
        Software::Leaves => leaves(&json(ctx, &format!("{LEAVES}/versions/{mc}/builds")).await?, mc),
        Software::Divinemc => divine(&json(ctx, &format!("{DIVINE}/versions/{mc}/builds/latest")).await?),
        Software::Leaf => only(leaf(&json(ctx, LEAF).await?)),
        Software::Canvas => only(canvas(&json(ctx, CANVAS).await?)),
        Software::ArclightForge | Software::ArclightNeoforge | Software::ArclightFabric => only(arclight(&json(ctx, ARCLIGHT).await?, s)),
        Software::Pufferfish => only(pufferfish(ctx).await?),
        Software::Mohist | Software::Youer => mohist(&json(ctx, &format!("{MOHIST}/{}/{mc}/builds", project(s))).await?, project(s), mc),
        Software::SpongeVanilla | Software::SpongeForge | Software::SpongeNeo => {
            let url = format!("{SPONGE}/{}/versions?tags=minecraft:{mc}&limit={SPONGE_BUILDS}", project(s));
            sponge(&json(ctx, &url).await?, s, mc)
        }
        _ => vec![],
    };
    // Sources disagree about the order. Sponge has no dates and sends the newest first.
    out.sort_by_key(|a| std::cmp::Reverse(a.build.released_at));
    let best = out.iter().position(|a| a.build.channel == BuildChannel::Stable).unwrap_or(0);
    if let Some(a) = out.get_mut(best) {
        a.build.recommended = true;
    }
    Ok(out)
}

/// The build somebody asked for, or the one to recommend, with everything needed to download it.
pub async fn find(ctx: &Ctx, s: Software, mc: &str, build: Option<&str>) -> Result<Artifact> {
    let all = artifacts(ctx, s, mc).await?;
    let mut a = match build {
        None => all.into_iter().find(|a| a.build.recommended).ok_or_else(|| no_build(s, mc))?,
        Some(b) => all.into_iter().find(|a| a.build.id == b).ok_or_else(|| {
            Error::not_found(format!("{} {b} does not exist for Minecraft {mc}", s.name())).hint("Pick another build from the list.")
        })?,
    };
    if a.url.starts_with(SPONGE) {
        let v = json(ctx, &a.url).await?;
        let f =
            list(&v["assets"]).iter().find(|x| x["classifier"] == "universal" && x["extension"] == "jar").ok_or_else(|| no_build(s, mc))?;
        a.url = text(&f["downloadUrl"]).ok_or_else(|| no_build(s, mc))?;
        a.hash = text(&f["sha1"]).map(Hash::Sha1);
    }
    Ok(a)
}

// ---------------------------------------------------------------- readers

fn fill(v: &Value) -> Vec<Artifact> {
    list(v)
        .iter()
        .filter_map(|b| {
            let f = &b["downloads"]["server:default"];
            let mut a = artifact(text(&b["id"])?, time(&b["time"]), channel(b["channel"].as_str()?), text(&f["url"])?);
            (a.size, a.hash) = (f["size"].as_u64(), sha256(&f["checksums"]["sha256"]));
            Some(a)
        })
        .collect()
}

fn purpur(v: &Value, mc: &str) -> Vec<Artifact> {
    list(&v["builds"]["all"])
        .iter()
        .filter(|b| b["result"] == "SUCCESS")
        .filter_map(|b| {
            let id = text(&b["build"])?;
            let c = channel(b["metadata"]["type"].as_str().unwrap_or_default());
            let mut a = artifact(id.clone(), time(&b["timestamp"]), c, format!("{PURPUR}/{mc}/{id}/download"));
            a.hash = text(&b["md5"]).map(Hash::Md5);
            Some(a)
        })
        .collect()
}

/// One release per version, whose file is replaced by every build.
fn leaf(v: &Value) -> Vec<(String, Artifact)> {
    let one = |r: &Value| {
        let mc = r["tag_name"].as_str()?.strip_prefix("ver-")?.to_string();
        let files = list(&r["assets"]);
        // 1.20.6 came twice. Paper went on with this kind of names.
        let f = files.iter().find(|f| f["name"].as_str().is_some_and(|n| n.contains("mojmap"))).or(files.first())?;
        let name = f["name"].as_str()?.strip_suffix(".jar")?;
        let number = name.rsplit('-').next().filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
        let words = r["body"].as_str().unwrap_or_default();
        let early = r["prerelease"] == true || words.contains("early dev build") || words.contains("Do not use in the production");
        let c = if early { BuildChannel::Beta } else { BuildChannel::Stable };
        let at = time(&f["updated_at"]).or(time(&r["published_at"]));
        let mut a = artifact(number.unwrap_or(&mc).to_string(), at, c, text(&f["browser_download_url"])?);
        (a.size, a.hash) = (f["size"].as_u64(), sha256(&f["digest"]));
        Some((mc, a))
    };
    list(v).iter().filter_map(one).collect()
}

/// `arclight-forge-1.20.1-1.0.6.jar`, `arclight-fabric-26.1.2-1.1.0-SNAPSHOT-9e3febe.jar`.
fn arclight(v: &Value, s: Software) -> Vec<(String, Artifact)> {
    let loader = s.loader().map(|l| l.as_str()).unwrap_or_default();
    let prefix = format!("arclight-{loader}-");
    let mut out = vec![];
    for r in list(v) {
        for f in list(&r["assets"]) {
            let Some(rest) = f["name"].as_str().and_then(|n| n.strip_prefix(&prefix)?.strip_suffix(".jar")) else { continue };
            let (Some((mc, id)), Some(url)) = (rest.split_once('-'), text(&f["browser_download_url"])) else { continue };
            // These names stood for the last version of the series, which cannot be told from here.
            if matches!(mc, "1.14" | "1.15" | "1.16") {
                continue;
            }
            let early = r["prerelease"] == true || id.contains("SNAPSHOT");
            let c = if early { BuildChannel::Beta } else { BuildChannel::Stable };
            let mut a = artifact(id.to_string(), time(&r["published_at"]), c, url);
            (a.size, a.hash) = (f["size"].as_u64(), sha256(&f["digest"]));
            out.push((mc.to_string(), a));
        }
    }
    out
}

fn canvas(v: &Value) -> Vec<(String, Artifact)> {
    list(&v["builds"])
        .iter()
        .filter(|b| b["result"] == "SUCCESS")
        .filter_map(|b| {
            let c = if b["isExperimental"] == true { BuildChannel::Alpha } else { channel(b["channelName"].as_str().unwrap_or_default()) };
            let mc = text(&b["channelVersion"]).filter(|v| is_release(v))?;
            Some((mc, artifact(text(&b["buildNumber"])?, time(&b["timestamp"]), c, text(&b["downloadUrl"])?)))
        })
        .collect()
}

/// A Jenkins with one job per series: `Pufferfish-1.21`.
async fn pufferfish(ctx: &Ctx) -> Result<Vec<(String, Artifact)>> {
    let v = json(ctx, &format!("{PUFFERFISH}/api/json?tree=jobs[name]")).await?;
    let jobs: Vec<&str> = list(&v["jobs"])
        .iter()
        .filter_map(|j| j["name"].as_str())
        .filter(|n| n.strip_prefix("Pufferfish-").is_some_and(is_release))
        .collect();
    let tree = "tree=builds[number,result,timestamp,artifacts[fileName,relativePath]]";
    let all = futures_util::future::try_join_all(jobs.iter().map(|j| async move {
        let v = json(ctx, &format!("{PUFFERFISH}/job/{j}/api/json?{tree}")).await?;
        Ok::<_, Error>(jenkins(&v, &format!("{PUFFERFISH}/job/{j}")))
    }))
    .await?;
    Ok(all.into_iter().flatten().collect())
}

fn jenkins(v: &Value, base: &str) -> Vec<(String, Artifact)> {
    list(&v["builds"])
        .iter()
        .filter(|b| b["result"] == "SUCCESS")
        .filter_map(|b| {
            let f = list(&b["artifacts"]).first()?;
            let mc = f["fileName"].as_str()?.split('-').find(|p| p.contains('.') && is_release(p))?.to_string();
            let (n, path) = (text(&b["number"])?, f["relativePath"].as_str()?);
            let url = format!("{base}/{n}/artifact/{path}");
            Some((mc, artifact(n, time(&b["timestamp"]), BuildChannel::Stable, url)))
        })
        .collect()
}

/// Only the newest build of a version is published.
fn divine(v: &Value) -> Vec<Artifact> {
    let f = &v["downloads"]["application"];
    let one = || {
        let mut a =
            artifact(text(&v["build"])?, time(&v["created_at"]), channel(v["channel"].as_str().unwrap_or_default()), text(&f["url"])?);
        (a.size, a.hash) = (f["size"].as_u64(), sha256(&f["sha256"]));
        Some(a)
    };
    one().into_iter().collect()
}

fn leaves(v: &Value, mc: &str) -> Vec<Artifact> {
    list(&v["builds"])
        .iter()
        .filter_map(|b| {
            let f = &b["downloads"]["application"];
            let id = text(&b["build"])?;
            let url = format!("{LEAVES}/versions/{mc}/builds/{id}/downloads/{}", f["name"].as_str()?);
            let mut a = artifact(id, time(&b["time"]), channel(b["channel"].as_str().unwrap_or_default()), url);
            a.hash = sha256(&f["sha256"]);
            Some(a)
        })
        .collect()
}

fn mohist(v: &Value, project: &str, mc: &str) -> Vec<Artifact> {
    list(v)
        .iter()
        .filter_map(|b| {
            let id = text(&b["id"])?;
            let url = format!("{MOHIST}/{project}/{mc}/builds/{id}/download");
            let mut a = artifact(id, time(&b["build_date"]), BuildChannel::Stable, url);
            a.hash = sha256(&b["file_sha256"]);
            let l = &b["loader"];
            a.build.loader = if project == "youer" { text(&l["neoforge_version"]) } else { text(&l["forge_version"]) };
            Some(a)
        })
        .collect()
}

/// `26.4.1-26.4.1.0-beta-22.0.0-RC3052`: the game, the loader when there is one, the interface, the build.
fn sponge(v: &Value, s: Software, mc: &str) -> Vec<Artifact> {
    let one = |(name, info): (&String, &Value)| {
        let api = info["tagValues"]["api"].as_str()?;
        let (loader, _) = name.strip_prefix(mc)?.strip_prefix('-')?.split_once(api)?;
        let c = if name.contains("-RC") { BuildChannel::Beta } else { BuildChannel::Stable };
        let mut a = artifact(name.clone(), None, c, format!("{SPONGE}/{}/versions/{name}", project(s)));
        a.build.loader = Some(loader.trim_end_matches('-').to_string()).filter(|l| !l.is_empty());
        Some(a)
    };
    v["artifacts"].as_object().into_iter().flatten().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers recorded in December 2026, shortened.
    #[test]
    fn reads_every_source() {
        let b = fill(&json!([{"id":133,"time":"2026-12-12T19:24:53Z","channel":"STABLE","downloads":{"server:default":{
            "name":"paper-1.21.11-133.jar","size":54844192,"checksums":{"sha256":"a".repeat(64)},"url":"https://fill-data.papermc.io/x.jar"}}}]));
        assert_eq!((b[0].build.id.as_str(), b[0].size, b[0].build.channel), ("133", Some(54_844_192), BuildChannel::Stable));
        assert_eq!(b[0].build.released_at, Some(1_797_103_493_000));

        let v = json!({"builds":{"all":[{"build":"1","result":"FAILURE","md5":null},
            {"build":"2537","result":"SUCCESS","timestamp":1765430737662i64,"metadata":{"type":"experimental"},"md5":"ab"}]}});
        let b = purpur(&v, "1.21.11");
        assert_eq!(
            (b.len(), b[0].build.channel, b[0].url.as_str()),
            (1, BuildChannel::Alpha, "https://api.purpurmc.org/v2/purpur/1.21.11/2537/download")
        );

        let release = |tag: &str, body: &str, file: &str| {
            json!({"tag_name":tag,"prerelease":false,"published_at":"2026-12-26T00:00:00Z","body":body,"assets":[
                {"name":file,"size":5,"digest":format!("sha256:{}", "b".repeat(64)),"browser_download_url":"https://github.com/x"}]})
        };
        let b = leaf(&json!([
            release("ver-26.3", "> This is the early dev build, only", "leaf-26.3-49.jar"),
            release("ver-1.21.1", "", "leaf-1.21.1.jar"),
            release("221221", "", "leaf-1.19.3.jar")
        ]));
        assert_eq!(b.iter().map(|(mc, a)| (mc.as_str(), a.build.id.as_str())).collect::<Vec<_>>(), [("26.3", "49"), ("1.21.1", "1.21.1")]);
        assert_eq!((b[0].1.build.channel, b[1].1.build.channel), (BuildChannel::Beta, BuildChannel::Stable));
        assert!(b[0].1.hash.is_some());

        let v = json!([
            release("a", "", "arclight-forge-1.20.1-1.0.6.jar"),
            release("b", "", "arclight-fabric-26.1.2-1.1.0-SNAPSHOT-9e3febe.jar"),
            release("c", "", "arclight-forge-1.16-1.0.19.jar")
        ]);
        let b = arclight(&v, Software::ArclightForge);
        assert_eq!((b.len(), b[0].0.as_str(), b[0].1.build.id.as_str()), (1, "1.20.1", "1.0.6"));
        let b = arclight(&v, Software::ArclightFabric);
        assert_eq!((b[0].1.build.id.as_str(), b[0].1.build.channel), ("1.1.0-SNAPSHOT-9e3febe", BuildChannel::Beta));

        let b = canvas(
            &json!({"builds":[{"result":"SUCCESS","buildNumber":1070,"downloadUrl":"https://jenkins.canvasmc.io/c.jar","channelVersion":"26.3","timestamp":1,"isExperimental":false,"channelName":"stable"},
            {"result":"ABORTED","buildNumber":1059,"downloadUrl":null,"channelVersion":"26.3"}]}),
        );
        assert_eq!((b.len(), b[0].0.as_str(), b[0].1.build.id.as_str()), (1, "26.3", "1070"));

        let v = json!({"builds":[{"number":39,"result":"SUCCESS","timestamp":2,"artifacts":[{"fileName":"pufferfish-paperclip-1.21.10-R0.1-SNAPSHOT-mojmap.jar","relativePath":"a/b.jar"}]},
            {"number":19,"result":"SUCCESS","timestamp":1,"artifacts":[{"fileName":"Pufferfish-1.17.1-R0.1-SNAPSHOT.jar","relativePath":"c.jar"}]},{"number":34,"result":"SUCCESS","artifacts":[]}]});
        let b = jenkins(&v, "https://ci/job/x");
        assert_eq!(b.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), ["1.21.10", "1.17.1"]);
        assert_eq!(b[0].1.url, "https://ci/job/x/39/artifact/a/b.jar");

        let b = divine(
            &json!({"build":13,"channel":"stable","created_at":"2026-12-10T23:31:06.598Z","downloads":{"application":{"url":"https://files.bxteam.org/d.jar","size":9,"sha256":"c".repeat(64)}}}),
        );
        assert!(b[0].hash.is_some() && divine(&Value::Null).is_empty());

        let b = leaves(
            &json!({"builds":[{"build":152,"time":"2026-04-28T16:30:01.633Z","channel":"experimental","downloads":{"application":{"name":"leaves-1.21.11.jar","sha256":"d".repeat(64)}}}]}),
            "1.21.11",
        );
        assert!(
            b[0].url.ends_with("/versions/1.21.11/builds/152/downloads/leaves-1.21.11.jar") && b[0].build.channel == BuildChannel::Alpha
        );

        let b = mohist(
            &json!([{"id":1064,"file_sha256":"e".repeat(64),"build_date":"2026-12-27T13:34:38Z","loader":{"neoforge_version":"21.1.269"}}]),
            "youer",
            "1.21.1",
        );
        assert_eq!(
            (b[0].build.loader.as_deref(), b[0].url.as_str()),
            (Some("21.1.269"), "https://api.mohistmc.com/project/youer/1.21.1/builds/1064/download")
        );

        let v = json!({"artifacts":{"26.4.1-26.4.1.0-beta-22.0.0-RC3052":{"recommended":false,"tagValues":{"api":"22.0.0","minecraft":"26.4.1"}}}});
        let b = sponge(&v, Software::SpongeNeo, "26.4.1");
        assert_eq!((b[0].build.loader.as_deref(), b[0].build.channel), (Some("26.4.1.0-beta"), BuildChannel::Beta));
        let v = json!({"artifacts":{"1.21.10-17.0.0":{"recommended":true,"tagValues":{"api":"17.0.0"}}}});
        let b = sponge(&v, Software::SpongeVanilla, "1.21.10");
        assert_eq!((b[0].build.loader.as_deref(), b[0].build.channel), (None, BuildChannel::Stable));

        // Anything unexpected is empty, never a panic.
        for odd in [Value::Null, json!([1]), json!({"builds": "x"}), json!([{"assets": [{}]}])] {
            assert!(fill(&odd).is_empty() && leaf(&odd).is_empty() && canvas(&odd).is_empty() && purpur(&odd, "1").is_empty());
            assert!(jenkins(&odd, "").is_empty() && leaves(&odd, "1").is_empty() && mohist(&odd, "x", "1").is_empty());
        }
    }
}
