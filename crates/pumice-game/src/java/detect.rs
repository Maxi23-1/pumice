//! Places where Java is usually installed.

use super::{JavaRuntime, probe};
use pumice_base::prelude::*;
use std::collections::HashSet;
use std::ffi::OsString;

/// Where to look. Built from the environment, and by hand in tests.
#[derive(Debug, Default, Clone)]
pub struct Places {
    /// Folders whose children are Java homes.
    pub parents: Vec<PathBuf>,
    /// Java homes or executables.
    pub homes: Vec<PathBuf>,
    /// Runtime folders of Minecraft launchers: `<component>/<platform>/<component>/bin`.
    pub runtimes: Vec<PathBuf>,
}

/// Every working runtime outside Pumice's own folder, newest first.
pub fn detect(ctx: &Ctx) -> Vec<JavaRuntime> {
    let mut places = Places::system(&|k| std::env::var_os(k));
    places.parents.extend(ctx.settings.get().dirs.java.iter().cloned());
    places.homes.extend(ctx.settings.get().dirs.java.iter().cloned());
    let own = ctx.paths.java();
    let exes: Vec<PathBuf> = places.executables().into_iter().filter(|e| !e.starts_with(&own)).collect();

    // One thread each: a stub that has to be started takes a tenth of a second.
    let found: Vec<JavaRuntime> = std::thread::scope(|s| {
        let jobs: Vec<_> = exes.iter().map(|e| s.spawn(move || probe::probe(e))).collect();
        jobs.into_iter()
            .filter_map(|j| match j.join() {
                Ok(Ok(rt)) => Some(rt),
                Ok(Err(e)) => {
                    tracing::debug!("skipping a Java: {e}");
                    None
                }
                Err(_) => None,
            })
            .collect()
    });
    let mut seen = HashSet::new();
    let mut out: Vec<_> = found.into_iter().filter(|r| seen.insert(real(&r.path))).collect();
    out.sort_by(|a, b| b.major.cmp(&a.major).then_with(|| probe::compare_versions(&b.version, &a.version)).then(a.path.cmp(&b.path)));
    out
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

impl Places {
    pub fn executables(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut add = |home: &Path| {
            if let Some(e) = probe::executable(home) {
                out.push(e);
            }
        };
        for h in &self.homes {
            add(h);
        }
        for p in &self.parents {
            for child in children(p) {
                add(&child);
            }
        }
        for r in &self.runtimes {
            for component in children(r) {
                for platform in children(&component) {
                    // The official launcher nests the component name twice.
                    add(&platform.join(component.file_name().unwrap_or_default()));
                    add(&platform);
                }
                add(&component);
            }
        }
        let mut seen = HashSet::new();
        out.retain(|e| seen.insert(real(e)));
        out
    }

    pub fn system(var: &dyn Fn(&str) -> Option<OsString>) -> Self {
        let mut p = Places::default();
        let dir = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        for k in ["JAVA_HOME", "JDK_HOME", "JRE_HOME"] {
            p.homes.extend(dir(k));
        }
        if let Some(path) = var("PATH") {
            let name = if cfg!(windows) { "java.exe" } else { "java" };
            p.homes.extend(std::env::split_paths(&path).map(|d| d.join(name)).filter(|e| e.is_file()));
        }
        let home = dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        if let Some(h) = &home {
            p.parents.extend([h.join(".jdks"), h.join(".sdkman/candidates/java"), h.join(".gradle/jdks")]);
            p.runtimes.push(h.join("curseforge/minecraft/Install/runtime"));
        }
        if cfg!(windows) {
            p.windows(&dir)
        } else if cfg!(target_os = "macos") {
            p.macos(home)
        } else {
            p.linux(home)
        }
        p
    }

    fn windows(&mut self, dir: &dyn Fn(&str) -> Option<PathBuf>) {
        const VENDORS: [&str; 11] = [
            "Java",
            "Eclipse Adoptium",
            "Eclipse Foundation",
            "AdoptOpenJDK",
            "Microsoft",
            "Zulu",
            "BellSoft",
            "Amazon Corretto",
            "RedHat",
            "SapMachine",
            "GraalVM",
        ];
        for root in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|k| dir(k)) {
            self.parents.extend(VENDORS.iter().map(|v| root.join(v)));
            self.runtimes.push(root.join("Minecraft Launcher/runtime"));
        }
        if let Some(local) = dir("LOCALAPPDATA") {
            self.parents.push(local.join("Programs/Eclipse Adoptium"));
            // The official launcher from the Microsoft Store.
            self.runtimes.push(local.join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime"));
        }
        if let Some(roaming) = dir("APPDATA") {
            self.runtimes.push(roaming.join(".minecraft/runtime"));
            self.parents.extend([
                roaming.join("PrismLauncher/java"),
                roaming.join("ModrinthApp/meta/java_versions"),
                roaming.join(".hmcl/java/windows-x86_64"),
            ]);
        }
        if let Some(h) = dir("USERPROFILE") {
            self.homes.extend(children(&h.join("scoop/apps")).into_iter().map(|a| a.join("current")));
        }
        #[cfg(windows)]
        self.homes.extend(registry());
    }

    fn macos(&mut self, home: Option<PathBuf>) {
        self.parents.push("/Library/Java/JavaVirtualMachines".into());
        for brew in ["/opt/homebrew/opt", "/usr/local/opt"] {
            self.homes.extend(
                children(Path::new(brew))
                    .into_iter()
                    .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains("openjdk")))
                    .map(|p| p.join("libexec/openjdk.jdk")),
            );
        }
        if let Some(h) = home {
            let support = h.join("Library/Application Support");
            self.parents.extend([
                h.join("Library/Java/JavaVirtualMachines"),
                support.join("PrismLauncher/java"),
                support.join("ModrinthApp/meta/java_versions"),
            ]);
            self.runtimes.push(support.join("minecraft/runtime"));
        }
    }

    fn linux(&mut self, home: Option<PathBuf>) {
        for d in
            ["/usr/lib/jvm", "/usr/lib64/jvm", "/usr/lib32/jvm", "/usr/java", "/opt/java", "/opt/jdks", "/opt/jvm", "/app/jdk", "/app/jre"]
        {
            self.parents.push(d.into());
        }
        self.homes.extend(["/opt/java", "/opt/jdk", "/run/current-system/sw/lib/openjdk", "/snap/openjdk/current/jdk"].map(PathBuf::from));
        if let Some(h) = home {
            let data = h.join(".local/share");
            self.parents.extend([data.join("PrismLauncher/java"), data.join("ModrinthApp/meta/java_versions")]);
            self.runtimes.push(h.join(".minecraft/runtime"));
        }
    }
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// Installers register their folder; this finds installations on other drives.
#[cfg(windows)]
fn registry() -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    /// `(key, path below each version, value with the folder)`
    const KEYS: [(&str, &str, &str); 13] = [
        (r"JavaSoft\Java Runtime Environment", "", "JavaHome"),
        (r"JavaSoft\Java Development Kit", "", "JavaHome"),
        (r"JavaSoft\JRE", "", "JavaHome"),
        (r"JavaSoft\JDK", "", "JavaHome"),
        (r"Eclipse Adoptium\JRE", r"hotspot\MSI", "Path"),
        (r"Eclipse Adoptium\JDK", r"hotspot\MSI", "Path"),
        (r"Eclipse Foundation\JRE", r"hotspot\MSI", "Path"),
        (r"Eclipse Foundation\JDK", r"hotspot\MSI", "Path"),
        (r"AdoptOpenJDK\JRE", r"hotspot\MSI", "Path"),
        (r"AdoptOpenJDK\JDK", r"hotspot\MSI", "Path"),
        (r"Microsoft\JDK", r"hotspot\MSI", "Path"),
        (r"Azul Systems\Zulu", "", "InstallationPath"),
        (r"BellSoft\Liberica", "", "InstallationPath"),
    ];
    let mut out = vec![];
    for root in [LOCAL_MACHINE, CURRENT_USER] {
        for software in ["SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            for (key, below, value) in KEYS {
                let Ok(k) = root.open(format!(r"{software}\{key}")) else { continue };
                let Ok(versions) = k.keys() else { continue };
                for v in versions {
                    let sub = if below.is_empty() { v } else { format!(r"{v}\{below}") };
                    if let Ok(home) = k.open(sub).and_then(|k| k.get_string(value)) {
                        out.push(PathBuf::from(home));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn java(home: &Path) {
        let exe = home.join("bin").join(if cfg!(windows) { "java.exe" } else { "java" });
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(exe, b"").unwrap();
    }

    #[test]
    fn finds_every_layout_once() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        java(&root.join("vendors/jdk-21"));
        java(&root.join("vendors/jre-8"));
        std::fs::create_dir_all(root.join("vendors/not-java")).unwrap();
        java(&root.join("runtime/java-runtime-gamma/windows-x64/java-runtime-gamma"));
        java(&root.join("alone"));
        let p = Places {
            parents: vec![root.join("vendors"), root.join("missing")],
            homes: vec![root.join("alone"), root.join("vendors/jdk-21"), root.join("nope")],
            runtimes: vec![root.join("runtime")],
        };
        let found = p.executables();
        assert_eq!(found.len(), 4, "{found:?}");
    }

    #[test]
    fn reads_the_environment() {
        let d = tempfile::tempdir().unwrap();
        java(&d.path().join("jh"));
        let bin = d.path().join("jh/bin");
        let (jh, home) = (d.path().join("jh"), d.path().join("user"));
        java(&home.join(".jdks/temurin-17"));
        let p = Places::system(&|k| match k {
            "JAVA_HOME" => Some(jh.clone().into()),
            "PATH" => Some(bin.clone().into()),
            "USERPROFILE" | "HOME" => Some(home.clone().into()),
            _ => None,
        });
        let own: Vec<_> = p.executables().into_iter().filter(|e| e.starts_with(d.path())).collect();
        assert_eq!(own.len(), 2, "JAVA_HOME and PATH name the same one: {own:?}");
    }
}
