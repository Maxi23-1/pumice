//! Where packs may send this computer.

use pumice_base::prelude::*;
use url::Url;

/// The list Modrinth publishes for `.mrpack`, plus the file servers of the catalogues, which
/// Pumice's own manifests may name.
const TRUSTED: &[&str] = &[
    "cdn.modrinth.com",
    "github.com",
    "raw.githubusercontent.com",
    "gitlab.com",
    "edge.forgecdn.net",
    "mediafilez.forgecdn.net",
    "mediafiles.forgecdn.net",
    "hangarcdn.papermc.io",
];

/// The host of a well-formed https address.
pub fn host_of(url: &str) -> Result<String> {
    let u = Url::parse(url)?;
    let host = u.host_str().ctx("The address has no host")?.to_ascii_lowercase();
    // Tests talk to a server on this computer.
    let local = cfg!(test) && host == "127.0.0.1";
    if u.scheme() != "https" && !local {
        return Err(Error::denied(format!("Refused to download from {host} without encryption")).hint("Only https addresses are accepted."));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(Error::denied("Refused an address with a user name in it"));
    }
    Ok(host)
}

pub fn is_trusted(host: &str) -> bool {
    TRUSTED.contains(&host)
}

/// Keep the addresses that are trusted or that the user agreed to.
pub fn allowed(urls: &[String], agreed: &[String]) -> std::result::Result<Vec<String>, Vec<String>> {
    let mut ok = vec![];
    let mut unknown = vec![];
    for u in urls {
        match host_of(u) {
            Ok(h) if is_trusted(&h) || agreed.iter().any(|a| a.eq_ignore_ascii_case(&h)) => ok.push(u.clone()),
            Ok(h) => unknown.push(h),
            Err(_) => unknown.push(Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "?".into())),
        }
    }
    if ok.is_empty() { Err(unknown) } else { Ok(ok) }
}

/// Addresses people copy from the browser that show a page instead of the file.
pub fn direct_url(url: &str) -> String {
    let Ok(mut u) = Url::parse(url.trim()) else { return url.trim().to_string() };
    let parts: Vec<String> = u.path_segments().map(|s| s.map(str::to_string).collect()).unwrap_or_default();
    match u.host_str() {
        Some("www.dropbox.com" | "dropbox.com") => {
            let keep: Vec<(String, String)> =
                u.query_pairs().filter(|(k, _)| k != "dl" && k != "raw").map(|(k, v)| (k.into(), v.into())).collect();
            u.query_pairs_mut().clear().extend_pairs(keep).append_pair("dl", "1");
        }
        Some("github.com") if parts.get(2).is_some_and(|p| p == "blob") => {
            let rest = parts[3..].join("/");
            return format!("https://raw.githubusercontent.com/{}/{}/{rest}", parts[0], parts[1]);
        }
        Some("gist.github.com") if parts.len() >= 2 && !parts.iter().any(|p| p == "raw") => {
            return format!("https://gist.githubusercontent.com/{}/{}/raw", parts[0], parts[1]);
        }
        Some("gitlab.com") => return url.trim().replace("/-/blob/", "/-/raw/"),
        _ => {}
    }
    u.into()
}

/// Stream an address into a file, never more than `max` bytes. A JSON document, which can only be a
/// manifest, is held to the smaller limit of those.
pub async fn fetch_limited(ctx: &Ctx, url: &str, dest: &Path, mut max: u64, task: &TaskCtx) -> Result<u64> {
    use futures_util::StreamExt;
    use std::io::Write;
    host_of(url)?;
    let too_big = |max: u64| Error::denied(format!("The file is larger than {} MB, so it was not downloaded", max >> 20));
    let r = ctx.net.send(ctx.net.request(pumice_base::reqwest::Method::GET, url)).await?;
    // A redirect may have led somewhere else.
    host_of(r.url().as_str())?;
    if r.content_length().is_some_and(|l| l > max) {
        return Err(too_big(max));
    }
    task.total(r.content_length().unwrap_or(0), pumice_base::tasks::Unit::Bytes);
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(dest)?);
    let mut body = r.bytes_stream();
    let mut size = 0u64;
    while let Some(chunk) = body.next().await {
        task.check()?;
        let chunk = chunk?;
        if size == 0 && chunk.first() == Some(&b'{') {
            max = max.min(crate::formats::manifest::MAX_MANIFEST);
        }
        size += chunk.len() as u64;
        if size > max {
            return Err(too_big(max));
        }
        f.write_all(&chunk)?;
        task.advance(chunk.len() as u64);
    }
    f.flush()?;
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_known_hosts() {
        let v = |s: &str| vec![s.to_string()];
        assert!(allowed(&v("https://cdn.modrinth.com/data/a"), &[]).is_ok());
        for bad in [
            "http://cdn.modrinth.com/a",
            "https://evil.example/a",
            "https://cdn.modrinth.com.evil.example/a",
            "https://x@cdn.modrinth.com/a",
            "file:///etc/passwd",
            "ftp://github.com/a",
            "nonsense",
        ] {
            assert!(allowed(&v(bad), &[]).is_err(), "{bad}");
        }
        assert!(allowed(&v("https://my.example/a"), &v("my.example")).is_ok());
        assert!(allowed(&v("http://my.example/a"), &v("my.example")).is_err(), "agreeing to a host is not agreeing to plain http");
        // One good mirror is enough, and the bad one is dropped.
        assert_eq!(allowed(&["https://evil.example/a".into(), "https://github.com/a".into()], &[]).unwrap(), ["https://github.com/a"]);
    }

    #[test]
    fn pages_become_files() {
        assert_eq!(
            direct_url("https://www.dropbox.com/scl/fi/x/a.json?rlkey=k&dl=0"),
            "https://www.dropbox.com/scl/fi/x/a.json?rlkey=k&dl=1"
        );
        assert_eq!(direct_url("https://github.com/a/b/blob/main/x/y.json"), "https://raw.githubusercontent.com/a/b/main/x/y.json");
        assert_eq!(direct_url("https://gist.github.com/me/abc"), "https://gist.githubusercontent.com/me/abc/raw");
        assert_eq!(direct_url("https://example.com/a.json"), "https://example.com/a.json");
    }
}
