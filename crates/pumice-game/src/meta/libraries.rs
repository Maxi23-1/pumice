//! Turn the library list of a version file into files to download and a class path.

use super::maven::Coord;
use super::merge::dedup;
use super::model::{FileRef, Library};
use super::rules::{allowed, no_features};
use crate::platform::{Arch, Os, Platform};
use pumice_base::prelude::*;

const MOJANG: &str = "https://libraries.minecraft.net/";
const CENTRAL: &str = "https://repo1.maven.org/maven2/";

/// One file in the shared `libraries` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibFile {
    /// Forward-slash path below `libraries`.
    pub path: String,
    /// Empty when the file comes out of an installer or an install step.
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    /// Legacy Forge: the file must match one of these.
    pub any_sha1: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeFile {
    pub lib: LibFile,
    pub exclude: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub classpath: Vec<LibFile>,
    /// Archives to unpack into the natives folder (versions before 1.19).
    pub natives: Vec<NativeFile>,
}

pub fn select(libs: &[Library], p: &Platform) -> Result<Selection> {
    // Rules first: the same library is listed once per system, with different versions.
    files(&dedup(libs.iter().filter(|l| allowed(&l.rules, p, &no_features)).cloned().collect()), p)
}

/// Every listed file, for the tools of an installer. Each tool names the exact versions it wants,
/// and two tools may want different ones.
pub fn select_for_tools(libs: &[Library], p: &Platform) -> Result<Vec<LibFile>> {
    let libs: Vec<Library> = libs.iter().filter(|l| allowed(&l.rules, p, &no_features)).cloned().collect();
    Ok(files(&libs, p)?.classpath)
}

fn files(libs: &[Library], p: &Platform) -> Result<Selection> {
    let mut out = Selection::default();
    for lib in libs {
        let coord = Coord::parse(&lib.name)?;
        if let Some(natives) = &lib.natives {
            if let Some(n) = native(lib, &coord, natives, p) {
                out.natives.push(n);
            }
            // Pure native packages have no Java part. When there is one, it is listed.
            if lib.downloads.as_ref().is_none_or(|d| d.artifact.is_none()) {
                continue;
            }
        } else if coord.classifier.as_deref().is_some_and(|c| names_other_arch(c, p.arch)) {
            continue;
        }
        let f = main_file(lib, &coord);
        if !out.classpath.iter().any(|x| x.path == f.path) {
            out.classpath.push(f);
        }
    }
    Ok(out)
}

fn main_file(lib: &Library, coord: &Coord) -> LibFile {
    let artifact = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref());
    match artifact {
        Some(a) => from_ref(a, coord),
        None => LibFile {
            url: format!("{}/{}", lib.url.as_deref().unwrap_or(MOJANG).trim_end_matches('/'), coord.path()),
            path: coord.path(),
            sha1: lib.sha1.clone(),
            size: lib.size,
            any_sha1: lib.checksums.clone(),
        },
    }
}

fn from_ref(a: &FileRef, coord: &Coord) -> LibFile {
    LibFile {
        path: a.path.clone().unwrap_or_else(|| coord.path()),
        url: a.url.clone(),
        sha1: a.sha1.clone().filter(|s| !s.is_empty()),
        // Zero stands for "unknown" in some loader files.
        size: a.size.filter(|s| *s > 0),
        any_sha1: vec![],
    }
}

fn native(lib: &Library, coord: &Coord, natives: &std::collections::BTreeMap<String, String>, p: &Platform) -> Option<NativeFile> {
    let bits = if p.arch == Arch::X86 { "32" } else { "64" };
    let classifier = natives.get(p.mojang_os())?.replace("${arch}", bits);
    let coord = coord.with_classifier(&classifier);
    let lib_file = match &lib.downloads {
        // A system can be announced here and still have no file. Mojang's launcher skips it too.
        Some(d) => from_ref(d.classifiers.get(&classifier)?, &coord),
        None => LibFile {
            url: format!("{}/{}", lib.url.as_deref().unwrap_or(MOJANG).trim_end_matches('/'), coord.path()),
            path: coord.path(),
            sha1: None,
            size: None,
            any_sha1: vec![],
        },
    };
    Some(NativeFile { lib: lib_file, exclude: lib.extract.clone().unwrap_or_default().exclude })
}

/// `natives-windows-arm64` on an x64 machine: listed for every Windows, useless on this one.
fn names_other_arch(classifier: &str, arch: Arch) -> bool {
    const SYSTEMS: [&str; 6] = ["natives-", "linux-", "osx-", "windows-", "macos-", "mac-"];
    if !SYSTEMS.iter().any(|s| classifier.starts_with(s)) {
        return false;
    }
    let named = if classifier.ends_with("arm64") || classifier.ends_with("aarch_64") || classifier.ends_with("aarch64") {
        Arch::Arm64
    } else if classifier.ends_with("x86_64") {
        Arch::X64
    } else if classifier.ends_with("-x86") {
        Arch::X86
    } else {
        return false;
    };
    named != arch
}

/// Processor type the game has to run with. Versions without ARM libraries run emulated on
/// Windows and macOS, so they need Java for x64.
pub fn target_arch(libs: &[Library], p: &Platform) -> Arch {
    if p.arch != Arch::Arm64 || p.os == Os::Linux {
        return p.arch;
    }
    let native_arm = libs.iter().any(|l| {
        l.name.starts_with("org.lwjgl:") && l.name.ends_with("arm64") && allowed(&l.rules, p, &no_features)
    });
    if native_arm { Arch::Arm64 } else { Arch::X64 }
}

/// Mojang publishes no LWJGL for Linux on ARM. The authors of LWJGL do, so use their build of the
/// same version, both the Java and the native part. Experimental: nobody supports this officially.
pub fn use_stock_lwjgl(libs: &[Library]) -> Result<Vec<Library>> {
    let mut out = Vec::with_capacity(libs.len());
    for l in libs {
        let c = Coord::parse(&l.name)?;
        if c.group != "org.lwjgl" {
            out.push(l.clone());
            continue;
        }
        if l.natives.is_some() && !c.version.starts_with("3.3") {
            return Err(Error::unsupported("This Minecraft version cannot run on Linux with an ARM processor")
                .hint("Minecraft 1.19 and newer can be tried."));
        }
        let classifier = match c.classifier.as_deref() {
            Some("natives-linux") => Some("natives-linux-arm64".to_string()),
            Some(n) if n.starts_with("natives-") => continue,
            other => other.map(str::to_string),
        };
        let stock = Coord { version: c.version.trim_end_matches("-mojang").to_string(), classifier, ..c };
        let class = stock.classifier.as_ref().map(|c| format!(":{c}")).unwrap_or_default();
        out.push(Library {
            name: format!("{}:{}:{}{class}", stock.group, stock.artifact, stock.version),
            url: Some(CENTRAL.into()),
            rules: l.rules.clone(),
            ..Library::default()
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake;

    fn libs(v: Value) -> Vec<Library> {
        serde_json::from_value(v).unwrap()
    }
    fn names(s: &Selection) -> Vec<&str> {
        s.classpath.iter().map(|l| l.path.rsplit('/').next().unwrap()).collect()
    }

    #[test]
    fn tools_get_the_exact_versions_they_name() {
        let l = libs(json!([
            {"name": "com.google.code.gson:gson:2.10.1", "downloads": {"artifact": {"url": "u"}}},
            {"name": "com.google.code.gson:gson:2.8.9", "downloads": {"artifact": {"url": "u"}}}
        ]));
        let p = fake(Os::Windows, Arch::X64, "10.0");
        assert_eq!(select(&l, &p).unwrap().classpath.len(), 1);
        assert_eq!(select_for_tools(&l, &p).unwrap().len(), 2);
    }

    #[test]
    fn new_style_natives_stay_on_the_class_path() {
        let l = libs(json!([
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.4.3-mojang/lwjgl-3.4.3-mojang.jar", "url": "u", "sha1": "a", "size": 1}}},
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang:natives-windows", "rules": [{"action": "allow", "os": {"name": "windows"}}], "downloads": {"artifact": {"url": "u", "sha1": "b", "size": 1}}},
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang:natives-windows-arm64", "rules": [{"action": "allow", "os": {"name": "windows"}}], "downloads": {"artifact": {"url": "u", "sha1": "c", "size": 1}}},
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang:natives-linux", "rules": [{"action": "allow", "os": {"name": "linux"}}], "downloads": {"artifact": {"url": "u", "sha1": "d", "size": 1}}},
            {"name": "io.netty:netty-transport-native-epoll:4.2.7:linux-aarch_64", "rules": [{"action": "allow", "os": {"name": "linux"}}], "downloads": {"artifact": {"url": "u"}}},
            {"name": "io.netty:netty-transport-native-epoll:4.2.7:linux-x86_64", "rules": [{"action": "allow", "os": {"name": "linux"}}], "downloads": {"artifact": {"url": "u"}}}
        ]));
        let win = select(&l, &fake(Os::Windows, Arch::X64, "10.0.26300")).unwrap();
        assert_eq!(names(&win), ["lwjgl-3.4.3-mojang.jar", "lwjgl-3.4.3-mojang-natives-windows.jar"]);
        assert!(win.natives.is_empty());
        let arm = fake(Os::Windows, Arch::Arm64, "10.0.26300");
        assert_eq!(names(&select(&l, &arm).unwrap()).len(), 3, "ARM keeps the plain package too");
        assert_eq!(target_arch(&l, &arm), Arch::Arm64);
        let linux = select(&l, &fake(Os::Linux, Arch::X64, "6")).unwrap();
        assert_eq!(names(&linux).last(), Some(&"netty-transport-native-epoll-4.2.7-linux-x86_64.jar"));
    }

    #[test]
    fn old_style_natives_are_unpacked() {
        let l = libs(json!([
            {"name": "org.lwjgl.lwjgl:lwjgl:2.9.4", "rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}], "downloads": {"artifact": {"url": "u"}}},
            {"name": "org.lwjgl.lwjgl:lwjgl:2.9.2", "rules": [{"action": "allow", "os": {"name": "osx"}}], "downloads": {"artifact": {"url": "u"}}},
            {"name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4", "natives": {"windows": "natives-windows", "linux": "natives-linux", "osx": "natives-osx"},
             "extract": {"exclude": ["META-INF/"]}, "downloads": {"classifiers": {"natives-windows": {"path": "p/w.jar", "url": "u", "sha1": "a", "size": 5}}}},
            {"name": "tv.twitch:twitch-platform:6.5", "natives": {"windows": "natives-windows-${arch}"},
             "downloads": {"classifiers": {"natives-windows-64": {"path": "p/t64.jar", "url": "u"}, "natives-windows-32": {"path": "p/t32.jar", "url": "u"}}}},
            {"name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.0", "natives": {"windows": "natives-windows"}}
        ]));
        let win = select(&l, &fake(Os::Windows, Arch::X64, "10.0")).unwrap();
        assert_eq!(names(&win), ["lwjgl-2.9.4.jar"], "packages without a Java part stay off the class path");
        assert_eq!(win.natives.iter().map(|n| n.lib.path.as_str()).collect::<Vec<_>>(), ["p/w.jar", "p/t64.jar"]);
        assert_eq!(win.natives[0].exclude, ["META-INF/"]);
        let x86 = select(&l, &fake(Os::Windows, Arch::X86, "10.0")).unwrap();
        assert_eq!(x86.natives[1].lib.path, "p/t32.jar");
        // Linux is announced but has no file here.
        assert!(select(&l, &fake(Os::Linux, Arch::X64, "6")).unwrap().natives.is_empty());
        assert_eq!(names(&select(&l, &fake(Os::Macos, Arch::X64, "14.0")).unwrap()), ["lwjgl-2.9.2.jar"]);
        assert_eq!(target_arch(&l, &fake(Os::Macos, Arch::Arm64, "14.0")), Arch::X64);
    }

    #[test]
    fn loader_libraries_get_an_address() {
        let l = libs(json!([
            {"name": "net.fabricmc:fabric-loader:0.20.1", "url": "https://maven.fabricmc.net/"},
            {"name": "com.google.guava:guava:17.0", "checksums": ["a", "b"]},
            {"name": "net.minecraftforge:forge:26.4.1-68.0.2:client", "downloads": {"artifact": {"path": "x.jar", "url": "", "sha1": "c", "size": 3}}}
        ]));
        let s = select(&l, &fake(Os::Linux, Arch::X64, "6")).unwrap();
        assert_eq!(s.classpath[0].url, "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar");
        assert!(s.classpath[1].url.starts_with(MOJANG) && s.classpath[1].any_sha1.len() == 2);
        assert_eq!(s.classpath[2].url, "");
    }

    #[test]
    fn linux_on_arm_uses_stock_lwjgl() {
        let l = libs(json!([
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang"},
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang:natives-linux", "rules": [{"action": "allow", "os": {"name": "linux"}}]},
            {"name": "org.lwjgl:lwjgl:3.4.3-mojang:natives-windows"},
            {"name": "a:b:1"}
        ]));
        let names: Vec<String> = use_stock_lwjgl(&l).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["org.lwjgl:lwjgl:3.4.3", "org.lwjgl:lwjgl:3.4.3:natives-linux-arm64", "a:b:1"]);
    }
}
