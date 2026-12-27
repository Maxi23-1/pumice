//! The machine we run on, described the way each download service names it.

use pumice_base::prelude::*;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Os {
    Windows,
    Macos,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    X64,
    X86,
    Arm64,
}

impl Arch {
    pub fn as_str(self) -> &'static str {
        match self {
            Arch::X64 => "x64",
            Arch::X86 => "x86",
            Arch::Arm64 => "arm64",
        }
    }

    /// Understands the names used by Java, Rust, Adoptium and Azul.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "amd64" | "x86_64" | "x64" | "x86-64" => Arch::X64,
            "x86" | "i386" | "i486" | "i586" | "i686" | "x32" => Arch::X86,
            "aarch64" | "arm64" => Arch::Arm64,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
    /// Dotted version, `10.0.26300` on Windows 11.
    pub version: String,
    /// Linux without glibc, such as Alpine.
    pub musl: bool,
}

impl Platform {
    pub fn current() -> &'static Platform {
        static P: OnceLock<Platform> = OnceLock::new();
        P.get_or_init(|| {
            let os = if cfg!(windows) {
                Os::Windows
            } else if cfg!(target_os = "macos") {
                Os::Macos
            } else {
                Os::Linux
            };
            let mut arch = Arch::parse(std::env::consts::ARCH).unwrap_or(Arch::X64);
            // A 32-bit launcher on 64-bit Windows should still pick 64-bit Java.
            if std::env::var("PROCESSOR_ARCHITEW6432").is_ok_and(|v| v.eq_ignore_ascii_case("amd64")) {
                arch = Arch::X64;
            }
            let musl = os == Os::Linux
                && ["/lib/ld-musl-x86_64.so.1", "/lib/ld-musl-aarch64.so.1"].iter().any(|p| Path::new(p).exists());
            Platform { os, arch, version: os_version(), musl }
        })
    }

    pub fn with_arch(&self, arch: Arch) -> Platform {
        Platform { arch, ..self.clone() }
    }

    /// Name used in the rules of version files.
    pub fn mojang_os(&self) -> &'static str {
        match self.os {
            Os::Windows => "windows",
            Os::Macos => "osx",
            Os::Linux => "linux",
        }
    }

    /// Identifies what an installation was made for: a data folder on a USB stick can move.
    pub fn id(&self) -> String {
        format!("{}-{}{}", self.mojang_os(), self.arch.as_str(), if self.musl { "-musl" } else { "" })
    }

    pub fn path_separator(&self) -> char {
        if self.os == Os::Windows { ';' } else { ':' }
    }

    /// Key in Mojang's runtime manifest. There is none for Linux on ARM or without glibc.
    pub fn mojang_java(&self) -> Option<&'static str> {
        match (self.os, self.arch) {
            (Os::Windows, Arch::X64) => Some("windows-x64"),
            (Os::Windows, Arch::X86) => Some("windows-x86"),
            (Os::Windows, Arch::Arm64) => Some("windows-arm64"),
            (Os::Macos, Arch::Arm64) => Some("mac-os-arm64"),
            (Os::Macos, _) => Some("mac-os"),
            (Os::Linux, _) if self.musl => None,
            (Os::Linux, Arch::X64) => Some("linux"),
            (Os::Linux, Arch::X86) => Some("linux-i386"),
            (Os::Linux, Arch::Arm64) => None,
        }
    }

    /// `(os, architecture)` for the Adoptium API.
    pub fn adoptium(&self) -> (&'static str, &'static str) {
        let os = match self.os {
            Os::Windows => "windows",
            Os::Macos => "mac",
            Os::Linux if self.musl => "alpine-linux",
            Os::Linux => "linux",
        };
        let arch = match self.arch {
            Arch::X64 => "x64",
            Arch::X86 => "x32",
            Arch::Arm64 => "aarch64",
        };
        (os, arch)
    }

    /// `(os, arch)` for the Azul API.
    pub fn azul(&self) -> (&'static str, &'static str) {
        let os = match self.os {
            Os::Windows => "windows",
            Os::Macos => "macos",
            Os::Linux if self.musl => "linux-musl",
            Os::Linux => "linux-glibc",
        };
        let arch = match self.arch {
            Arch::X64 => "x64",
            Arch::X86 => "x86",
            Arch::Arm64 => "arm64",
        };
        (os, arch)
    }

    /// Generational ZGC needs memory APIs that came with Windows 10 1803.
    pub fn supports_zgc(&self) -> bool {
        self.arch != Arch::X86
            && (self.os != Os::Windows || compare_dotted(&self.version, "10.0.17134") != std::cmp::Ordering::Less)
    }
}

/// Compare `10.0.17134` style versions number by number. Missing parts count as zero.
pub fn compare_dotted(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<u64> {
        s.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
    };
    let (mut a, mut b) = (parts(a), parts(b));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a.cmp(&b)
}

#[cfg(windows)]
fn os_version() -> String {
    let read = || -> Option<String> {
        let k = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok()?;
        let build = k.get_string("CurrentBuildNumber").ok()?;
        // The major number only exists since Windows 10; before that there is a single string.
        match k.get_u32("CurrentMajorVersionNumber") {
            Ok(major) => Some(format!("{major}.{}.{build}", k.get_u32("CurrentMinorVersionNumber").unwrap_or(0))),
            Err(_) => Some(format!("{}.{build}", k.get_string("CurrentVersion").ok()?)),
        }
    };
    read().unwrap_or_else(|| "10.0".into())
}

#[cfg(target_os = "macos")]
fn os_version() -> String {
    let read = || -> Option<String> {
        let s = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
        let after = s.split("<key>ProductVersion</key>").nth(1)?;
        Some(after.split("<string>").nth(1)?.split("</string>").next()?.trim().to_string())
    };
    read().unwrap_or_else(|| "12.0".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn os_version() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string()).unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn fake(os: Os, arch: Arch, version: &str) -> Platform {
    Platform { os, arch, version: version.into(), musl: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn dotted_versions() {
        assert_eq!(compare_dotted("10.0.26300", "10.0.17134"), Greater);
        assert_eq!(compare_dotted("10.0", "10.0.0"), Equal);
        assert_eq!(compare_dotted("6.1.7601", "10.0.1"), Less);
        assert_eq!(compare_dotted("6.8.0-45-generic", "6.8"), Equal);
    }

    #[test]
    fn current_platform_is_described() {
        let p = Platform::current();
        assert!(p.version.starts_with(|c: char| c.is_ascii_digit()), "{}", p.version);
        assert!(!fake(Os::Windows, Arch::X64, "10.0.16299").supports_zgc());
        assert!(fake(Os::Windows, Arch::X64, "10.0.17134").supports_zgc());
        assert!(fake(Os::Linux, Arch::Arm64, "5.4").supports_zgc());
        assert!(!fake(Os::Linux, Arch::X86, "5.4").supports_zgc());
    }
}
