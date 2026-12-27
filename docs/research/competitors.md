# Competitors: Minecraft Java launchers, December 2026

Research date: 2026-12-27.

**How to read the tags**

| Tag | Meaning |
|---|---|
| VERIFIED | Read in the source at the linked commit, in a release asset list, or on the vendor's own site. "VERIFIED (README)" means the project says so and I did not find or run the code |
| UNVERIFIED | Third-party claim, search snippet, inference, or something I could not open |

- No launcher was installed or run. Feature claims come from source code, so a feature can exist in code and still be hidden or unfinished.
- **"Not found" is not proof of absence.** It means a text search of the source found nothing. Closed launchers (Dawn, CurseForge, Lunar, the official one) could not be searched at all.
- A tag at the head of a table or list covers all of it unless a line has its own tag.
- Some sites (CurseForge, GamesBeat, The Hacker News) answer scripts with HTTP 403. Their links open in a browser. CurseForge facts were read through a page reader.

## 0. What matters for Pumice

1. **"Lightweight, open source, Rust" is no longer a difference by itself.** Millida (Rust, Tauri 2, 1,292 stars in five months), Pandora (Rust, GPUI), Axolotl and the Modrinth App (Rust, Tauri 2), Conic (Rust, Slint) and Arctic (Rust, egui) all exist. VERIFIED
2. **The advanced ideas have mostly shipped once, usually in tiny projects.** Mod bisect, snapshots, dependency graphs, per-mod load times and benchmarks each exist somewhere (section 7). No single launcher found has all of them in a polished, cross-platform form. That combination is the opening.
3. **Settings sync is a solved problem in the Modrinth App and a weak one in Pandora.** Match Modrinth's model, not Pandora's (section 4).
4. **The biggest brands have clear weak points.** The Modrinth App and CurseForge show ads, Modrinth has no CurseForge content, Prism has no settings sync or crash analysis, and Pandora has no Quilt. VERIFIED, sections 2 and 3
5. **Windows ARM is under-served.** Prism, Modrinth, Axolotl, Conic, OneClient and QuantumLauncher ship it. Pandora, XMCL, Millida, GDLauncher, Kelvin and Arctic do not. VERIFIED from release assets

## 1. Releases and download sizes

VERIFIED. Sizes are bytes from the GitHub release API, the vendor's update feed, or the `Content-Length` header. One MiB is 1,048,576 bytes.

| Launcher | Version and date | Asset | Size | Source |
|---|---|---|---|---|
| Pandora | 6.0.0, 2026-09-17 | `PandoraLauncher-Windows-x86_64-Setup.exe` | 14,241,267 (13.6 MiB) | [panrel](https://github.com/Moulberry/PandoraLauncher/releases/tag/v6.0.0) |
| | | `PandoraLauncher-Windows-x86_64-Portable.exe` | 55,945,216 (53.4 MiB) | |
| | | `PandoraLauncher-Linux-x86_64.AppImage` | 25,668,088 (24.5 MiB) | |
| | | `PandoraLauncher.dmg` | 33,257,981 (31.7 MiB) | |
| Prism | 12.0.0, 2026-12-01 | `PrismLauncher-Windows-MSVC-Setup-12.0.0.exe` | 24,189,520 (23.1 MiB) | [prismrel](https://github.com/PrismLauncher/PrismLauncher/releases/tag/12.0.0) |
| | | `PrismLauncher-Windows-MSVC-arm64-Setup-12.0.0.exe` | 22,491,616 (21.4 MiB) | |
| | | `PrismLauncher-Linux-x86_64.AppImage` | 98,427,192 (93.9 MiB) | |
| | | `PrismLauncher-Linux-aarch64.AppImage` | 95,961,296 (91.5 MiB) | |
| | | `PrismLauncher-macOS-12.0.0.dmg` | 46,164,107 (44.0 MiB) | |
| Modrinth App | 0.25.1, 2026-12-21 | `Modrinth App_0.25.1_x64-setup.exe` | 34,408,064 (32.8 MiB) | [mrupd](https://launcher-files.modrinth.com/updates.json) |
| | | `Modrinth App_0.25.1_arm64-setup.exe` | 33,158,512 (31.6 MiB) | |
| | | `Modrinth App_0.25.1_universal.dmg` | 78,676,946 (75.0 MiB) | |
| | | `Modrinth App_0.25.1_amd64.AppImage` | 122,677,752 (117.0 MiB) | |
| | | `Modrinth App_0.25.1_amd64.deb` | 40,997,794 (39.1 MiB) | |
| MultiMC | 0.7.0 series, build 5.0.4344, 2026-11-19 | `MultiMC-windows-x86-qt5.15.zip` | 19,772,994 (18.9 MiB) | [mmcdl](https://files.multimc.org/downloads/builds.html) |
| XMCL | 0.77.3, 2026-12-20 | `xmcl-0.77.3-win32-x64.zip` | 145,084,254 (138.4 MiB) | [xmclrel](https://github.com/Voxelum/x-minecraft-launcher/releases/tag/v0.77.3) |
| | | `xmcl-deskgap-0.77.3-win32-x64.exe` | 21,229,581 (20.2 MiB) | |
| | | `xmcl-0.77.3-x86_64.AppImage` | 127,307,159 (121.4 MiB) | |
| | | `xmcl-0.77.3-arm64.dmg` | 133,302,008 (127.1 MiB) | |
| GDLauncher Carbon | 2.0.40, 2026-07-30 | `GDLauncher__2.0.40__win__x64.exe` | 168,357,024 (160.6 MiB) | [carbonyml](https://cdn-raw.gdl.gg/launcher/latest.yml) |
| | | `GDLauncher__2.0.40__mac__universal.dmg` | 359,689,870 (343.0 MiB) | |
| | | `GDLauncher__2.0.40__linux__x64.AppImage` | 197,400,361 (188.3 MiB) | |
| Conic | 0.1.0-alpha.12, 2026-12-15 | `conic-launcher_0.1.0-alpha.12_x64_en-US.msi` | 14,127,104 (13.5 MiB) | [conicrel](https://github.com/conic-apps/launcher/releases) |
| | | `conic-launcher_0.1.0-alpha.12_arm64_en-US.msi` | 13,414,400 (12.8 MiB) | |
| | | `conic-launcher_0.1.0-alpha.12_amd64.AppImage` | 19,743,936 (18.8 MiB) | |
| | | `conic-launcher-0.1.0-alpha.12-arm64.dmg` | 15,819,794 (15.1 MiB) | |
| ATLauncher | 3.4.43.1, 2026-12-15 | `ATLauncher-3.4.43.1.exe` (no Java included) | 28,962,275 (27.6 MiB) | [atlrel](https://github.com/ATLauncher/ATLauncher/releases/tag/v3.4.43.1) |
| Dawn | 0.2.0.579, 2026-12-26 | `dawn-launcher-0.2.0.579-mac-aarch64.dmg` | 410,727,793 (391.7 MiB) | [brewdawn](https://formulae.brew.sh/cask/dawn) |
| CurseForge | 1.342.0-45837, 2026-12-22 | `curseforge-latest.dmg` | 284,745,594 (271.6 MiB) | [cfbrew](https://formulae.brew.sh/cask/curseforge) |
| | | `curseforge-latest-linux.AppImage` | 149,090,880 (142.2 MiB) | |
| Lunar | 3.8.12, 2026-12-26 | `Lunar Client v3.8.12-ow-arm64.dmg` | 147,168,875 (140.4 MiB) | [lunarbrew](https://formulae.brew.sh/cask/lunar-client) |
| Official | bootstrapper only | `MinecraftInstaller.exe` | 33,908,768 (32.3 MiB) | [mcdl](https://www.minecraft.net/en-us/download) |
| Millida | 2.28.0, 2026-12-25 | `Millida-Launcher_2.28.0_x64-setup.exe` | 73,609,520 (70.2 MiB) | [milrel](https://github.com/millida/launcher/releases) |
| | | `Millida-Launcher_2.28.0_amd64.AppImage` | 221,088,248 (210.8 MiB) | |
| Axolotl | 1.11.6, 2026-12-18 | `Axolotl_Launcher_1.11.6_x64_nsis-setup.exe` | 82,199,877 (78.4 MiB) | [axrel](https://github.com/Axolotl-Launcher/Axolotl/releases/tag/v1.11.6) |
| | | `Axolotl_Launcher_1.11.6_arm64_nsis-setup.exe` | 76,142,819 (72.6 MiB) | |
| Pawrinth | 0.3.0, 2026-12-22 | `Pawrinth-Setup.exe` | 31,205,825 (29.8 MiB) | [pawrel](https://github.com/pawmerized/Pawrinth/releases/tag/v0.3.0) |
| Arctic | 0.7.12, 2026-12-26 | `arctic-launcher-windows-x64.exe` | 45,951,944 (43.8 MiB) | [arcrel](https://github.com/brksfrb/arctic-launcher/releases) |
| Agora | 0.9.3, 2026-10-10 | `Agora.Launcher_0.9.3_x64-setup.exe` | 8,050,656 (7.7 MiB) | [agrel](https://github.com/agora-mc/Agora-Mod-Manager/releases/tag/v0.9.3) |
| Basalt | 1.0.0-dev.20.1, 2026-09-11, pre-release | `Basalt.Launcher_1.0.0_x64-setup.exe` | 11,526,836 (11.0 MiB) | [basrel](https://github.com/MegalithOfficial/basalt-launcher/releases) |
| Kelvin | 1.2.0, 2026-07-16 | `Kelvin-win-Setup.exe` | 78,269,096 (74.6 MiB) | [kelrel](https://github.com/xponer/kelvin-launcher/releases/tag/v1.2.0) |
| Kaede | 0.0.1, 2026-08-22 | `kaede_0.0.1_x64-setup.exe` | 7,925,831 (7.6 MiB) | [kaerel](https://github.com/kaede-basement/kaede/releases) |
| OneClient (Polyfrost) | 2.16.1, 2026-12-24 | `OneClient_2.16.1_windows_aarch64.exe` | 23,506,664 (22.4 MiB) | [oneclient](https://github.com/Polyfrost/OneLauncher/releases) |
| QuantumLauncher | 0.5.1, 2026-03-17 | `quantum_launcher_windows_x86_64.zip` | 8,493,238 (8.1 MiB) | [quantum](https://github.com/Mrmayman/quantumlauncher/releases/tag/v0.5.1) |
| HMCL | 3.17.3, 2026-11-27 | `HMCL-3.17.3.exe` | 12,109,954 (11.5 MiB) | [hmclrel](https://github.com/HMCL-dev/HMCL/releases/tag/v3.17.3) |
| Technic | 4.0-1184, 2026-12-19 | `launcher-4.0-1184.exe` | 16,413,659 (15.7 MiB) | [technicrel](https://github.com/TechnicPack/LauncherV3/releases) |

**Reading.** Small Tauri 2 launchers stay between 7 and 11 MiB on Windows (Agora, Basalt, Kaede). Larger ones on the same stack take 30 to 78 MiB. The stack does not cap the size; bundled assets do. AppImages from these Tauri projects are 85 to 211 MiB. The likely cause is the bundled WebKitGTK, UNVERIFIED.

## 2. Comparison matrix

Cells are VERIFIED from the sources in section 3 unless they end in `(U)`, which means UNVERIFIED. "none found" follows the caveat at the top. `?` means not checked.

### 2.1 Open source, established

| | Prism | MultiMC | Modrinth App | Pandora | XMCL | ATLauncher |
|---|---|---|---|---|---|---|
| License | GPL-3.0 | Apache-2.0, branding reserved | GPL-3.0, branding reserved | MIT | MIT | GPL-3.0 |
| Stack | C++, Qt 6 | C++, Qt 5 | Rust, Tauri 2, Vue | Rust, GPUI | TypeScript, Electron or DeskGap | Java, Swing |
| Windows ARM | yes | no, planned | yes | no | no | runs on Java (U) |
| Linux ARM | yes | no | yes | no | yes | runs on Java (U) |
| macOS ARM | yes | no | yes | yes | yes | runs on Java (U) |
| Microsoft account | yes | yes | yes | yes | yes | yes |
| Offline account | after adding a Microsoft one | after adding a Microsoft one | no | yes | yes, plus Yggdrasil servers | ? |
| Java download | yes | no, planned | yes | yes, Mojang runtimes | yes | yes (U) |
| Loaders | Fabric, Forge, NeoForge, Quilt, LiteLoader | same | Fabric, Forge, NeoForge, Quilt | Fabric, Forge, NeoForge | + OptiFine, LabyMod | + Legacy Fabric, Paper, Purpur |
| Content sources | Modrinth, CurseForge, FTB, ATLauncher, Technic | Modrinth, FTB, ATLauncher, Technic | Modrinth only | Modrinth, CurseForge | Modrinth, CurseForge, FTB | ATLauncher, CurseForge, Modrinth, FTB, Technic |
| Imports | MultiMC zip, mrpack, CurseForge zip, FTB App | MultiMC zip, FTB App | MultiMC, Prism, ATLauncher, GDLauncher, CurseForge | Prism, MultiMC, CurseForge, Modrinth, ATLauncher | CurseForge, Modrinth, MultiMC, official | packs from its sources |
| Exports | zip, mrpack, CurseForge zip, mod list | zip, mrpack | mrpack | zip, mrpack, CurseForge zip | mrpack, CurseForge zip, zip, packwiz | CurseForge, mrpack, both, MultiMC |
| Server hosting | none found | none found | paid Modrinth Hosting | none found | local, SSH remote, rental | local servers |
| World tools | list, external tools | list | list | list | list, region map | backups |
| NBT editor | none, opens external tools | none | none found | none found | none found | none found |
| Crash analysis | exit state only | exit state only | mclo.gs analysis | log upload only | yes, plus AI agent | none found |
| Theming | custom CSS/QSS, icon packs | theme system and editor | built-in | themes | themes, community themes | 17 built-in |
| Plugin system | none found | none found | none found | none found | none found, has an agent/MCP interface | none found |
| CLI | launch, import, offline, server, world | same set | none, deep links only | `--run-instance` | agent CLI | launch, launch server |
| Screenshots | per instance, upload | per instance | global page and editor | per instance | yes | ? |
| Resource pack merging | none found | none found | none found | none found | none found | none found |
| Play stats | time | time | time | time, sessions | time | launch count |
| Snapshots, rollback | none found | none found | internal, for failed installs | none found | scheduled backups | manual backups |
| Settings sync | none | none | per setting, version-aware | whole files, junctions | none found | none found |
| Shared content store | link options on copy | none found | sha512, links | sha1, links | links | none found |
| Ads | no | no | yes, paid plan removes | no | no | no |
| Telemetry | none found | none found | yes, opt-out | none found | yes, opt-out | yes, opt-out |

### 2.2 Commercial, source-available and alpha

| | GDLauncher Carbon | Dawn | CurseForge app | Official | Lunar | Conic |
|---|---|---|---|---|---|---|
| License | BUSL-1.1, GPL-3.0 after four years | proprietary | proprietary | proprietary | proprietary | GPL-3.0 |
| Stack | Rust core, Electron, SolidJS | Kotlin, Compose | Electron, Overwolf | native + web (U) | Electron | Rust, Slint |
| Windows ARM | no | no (U) | no (U) | ? | no (U) | yes |
| Linux ARM | no | no (U) | no (U) | no (U) | no | yes |
| macOS ARM | yes | yes, Intel unclear | yes | yes (U) | yes | yes |
| Microsoft account | yes | required | uses the official launcher (U) | required | required (U) | yes |
| Offline account | no, can launch with an expired login | no | no (U) | no | no (U) | yes, plus Yggdrasil |
| Java download | yes | yes | ? | yes, per version | bundled (U) | ? |
| Loaders | Fabric, Forge, NeoForge, Quilt | Fabric, Forge, NeoForge | Fabric, Forge, NeoForge, Quilt | none | own client, Fabric mods | Fabric, Forge, NeoForge, Quilt |
| Content sources | CurseForge, Modrinth | Modrinth | CurseForge | none | ? | Modrinth, CurseForge |
| Imports | about 15 launchers and pack formats | mrpack, dawnpack, lcpack, `.minecraft` | CurseForge zip | none | ? | HMCL, MCBBS, MultiMC, mrpack, CurseForge |
| Exports | CurseForge, mrpack, gdlpack | ? | CurseForge zip | none | ? | ? |
| Server hosting | local servers | Aternos integration | ? | Realms | Hosted Worlds | none found |
| World tools | map, level name, duplicate, data packs | ? | ? | ? | ? | map with seed maps |
| Crash analysis | basic causes | log upload | ? | no (U) | ? | yes, HMCL rules |
| Theming | yes | ? | ? | no | ? | 4 themes, backgrounds |
| Plugin system | none found | ? | ? | none | ? | none found |
| Cosmetics store | no | yes | no | no | yes | no |
| Snapshots, rollback | none found | ? | ? | none | ? | none found |
| Settings sync | none found | auto-sync groups | ? | none | shared `.minecraft` | none found |
| Ads | one banner | yes | yes, paid plan removes | no | ? | no |
| Telemetry | yes | yes | ? | yes, has a setting | ? | none found |

### 2.3 New or newly relevant in 2026

| | Millida | Axolotl | Arctic | Pawrinth | Agora | Kelvin | Basalt | Kaede |
|---|---|---|---|---|---|---|---|---|
| Stars | 1,292 | 1,063 | 51 | 3 | 1 | 1 | 106 | 34 |
| License | GPL-3.0 | GPL-3.0 desktop packages | GPL-3.0 | GPL-3.0 | GPL-3.0 | MIT | GPL-3.0 | GPL-3.0 |
| Stack | Rust, Tauri 2, React 19 | Rust, Tauri 2, Vue (Modrinth fork) | Rust, egui | Rust, Tauri 2, Vue (Modrinth fork) | Rust, Tauri 2, React | C#, web UI | Rust, Tauri 2, React | Rust, Tauri, Vue |
| Platforms | Win, macOS, Linux + ARM | Win + ARM, macOS, Linux + ARM | Win, Linux | Windows | Win, macOS, Linux | Windows | Win, macOS ARM, Linux | Win, macOS, Linux |
| Mod bisect | automatic | none found | none found | guided | guided | automatic | none found | none found |
| Snapshots | yes | yes, deduplicated | worlds only | yes, update history | yes, with diff | mods, before updates | yes, deduplicated | none found |
| Dependency graph view | none found | yes, interactive | none found | none found | list, graph in development | problem list only | none found | none found |
| Per-mod load time | none found | none found | none found | none found | none found | estimate | none found | none found |
| Benchmark | launch stages | none found | none found | none found | none found | boot and FPS | none found | none found |
| NBT editor | none found | yes | none found | none found | none found | none found | none found | none found |
| Plugin system | none found | none found | none found | none found | yes, for game support | none found | none found | yes, with permissions |
| Settings sync | three-way per key | inherited from Modrinth | version-aware | inherited from Modrinth | per key | none found | none found | none found |

## 3. Launcher notes

### Prism Launcher

VERIFIED at [PrismLauncher/PrismLauncher](https://github.com/PrismLauncher/PrismLauncher), at the commit in the links.

- 11,498 stars. Version 12.0.0 added Windows ARM MSVC builds to its asset list, several instance folders, group icons, templates, mod update locks and a dependency tooltip: [prismrel](https://github.com/PrismLauncher/PrismLauncher/releases/tag/12.0.0)
- An offline account needs a Microsoft account first: [prism/AccountListPage.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/ui/pages/global/AccountListPage.cpp)
- CLI flags are `--dir`, `--launch`, `--server`, `--world`, `--profile`, `--offline` and `--import`: [prism/main.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/main.cpp)
- Copying an instance can use symlinks, hard links or reflink clones: [prism/InstanceCopyPrefs.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/InstanceCopyPrefs.cpp)
- Profilers are launched as external tools (JProfiler, VisualVM), and so are world tools: [prism/ExternalToolsPage.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/ui/pages/global/ExternalToolsPage.cpp)
- No telemetry, ads, settings sync or crash explanation found in source.
- **Position:** the reference for power users. Beat it on guidance, not on option count.

### MultiMC

VERIFIED.

- Development restarted. The post of 2026-11-15 announces a new updater, themes with an editor, and plans for ARM64, Qt 6, Java management and CurseForge: [mmcnew](https://multimc.org/posts/a-new-start.html)
- GitHub releases stop at 0.6.14. Builds come from its own server: [mmcdl](https://files.multimc.org/downloads/builds.html)
- The source is Apache-2.0 and the branding is not licensed: [multimc/COPYING.md](https://github.com/MultiMC/Launcher/blob/b56ab2ebed03c8e33ed8829b3fc1d24b8df332b5/COPYING.md)
- Offline play needs an owning account.

### Modrinth App

VERIFIED at [modrinth/code](https://github.com/modrinth/code).

- Very active: 0.16 shared instances (July), 0.19 to 0.20 settings sync (August, September), 0.21 content store (September), 0.24 sandboxing (December): [mrrel](https://github.com/modrinth/code/releases), [mrshared](https://modrinth.com/news/article/shared-instances), [mrsand](https://modrinth.com/news/article/sandboxing/)
- Sandbox uses AppContainer on Windows, the system sandbox on macOS and bubblewrap on Linux: [mrsand](https://modrinth.com/news/article/sandboxing/)
- Content store: files are stored by sha512 and reflinked, hard linked or copied into instances, with verify, repair and a usage view: [modrinth/content_store](https://github.com/modrinth/code/tree/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/content_store)
- Crash analysis sends the log to `api.mclo.gs` and shows the problems it returns. The code calls it "best-effort": [modrinth/index.vue](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/apps/app-frontend/src/pages/instance/logs/index.vue), [modrinth/v1.ts](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/api-client/src/modules/mclogs/insights/v1.ts). **This sends log text to a third party**, so doing the same analysis locally is a real privacy difference
- Default memory comes from total RAM only, in coarse tiers: [modrinth/jre.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/api/jre.rs)
- Ads run in a separate web view: [modrinth/ads.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/apps/app/src/api/ads.rs). Telemetry is on unless disabled: [modrinth/app_analytics.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/app_analytics.rs)
- No CurseForge content, no offline account, no real CLI.
- **Position:** the strongest open competitor. Two 2026 forks, Axolotl and Pawrinth, both remove the ads and add CurseForge, which suggests demand for exactly that.

### Pandora

VERIFIED at [Moulberry/PandoraLauncher](https://github.com/Moulberry/PandoraLauncher).

- 972 stars, MIT. The README calls it work in progress and says monetization is "Unlikely": [pandora/README.md](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/README.md)
- Secrets are kept in the OS key store: [pandora/secret.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/auth/src/secret.rs)
- Has a game sandbox, log redaction and mclo.gs upload. No Quilt, no crash explanation, no Windows or Linux ARM builds.
- Imports accounts from other launchers as well as instances. **Do not copy that**: reading another program's tokens is a trust problem.
- Sync details are in section 4.

### Dawn (formerly Feather Client)

**Verdict: the claim is true.** Dawn is the renamed Feather Client under new ownership.

| Claim | Tag | Source |
|---|---|---|
| "Feather has been acquired by InPvP and everyone is being moved over to Dawn" | VERIFIED | [feather](https://feathermc.com/) |
| Dawn Client is the same codebase that shipped as Feather Client before the rebrand | VERIFIED | [dawn3p](https://dawn.gg/thirdparty) |
| The Homebrew package installs an app bundle named "Dawn (Feather).app", version 0.2.0.579 | VERIFIED | [brewdawn](https://formulae.brew.sh/cask/dawn) |
| The Dawn Launcher is a new Kotlin and Compose application | VERIFIED | [dawn3p](https://dawn.gg/thirdparty) |
| InPvP bought the client technology and user base; announced on 21 May; the seller was Silentstack | UNVERIFIED, search snippet only | [gamesbeat](https://gamesbeat.com/inpvp-acquires-feather-client-rebrands-as-dawn-exclusive/) |
| **`github.com/dawn-launcher` is the official source** | **False.** VERIFIED: a personal account created 2026-06-03 with one small Electron project, no link to InPvP | [dawngh](https://github.com/dawn-launcher) |
| The macmyths page explains the Feather history | False. VERIFIED: it describes Dawn and does not mention Feather | [macmyths](https://macmyths.com/apps/dawn/) |

- Proprietary. Paid for by ads and a cosmetics store. Needs a Microsoft account that owns the game. VERIFIED: [dawndl](https://dawn.gg/download)
- Fabric, Forge and NeoForge, no Quilt. Modrinth content. Downloads Java itself. Can upload redacted logs to mclo.gs after a crash. VERIFIED: [dawnmods](https://dawn.gg/minecraft-mod-launcher)
- Windows, macOS, and Linux as Flatpak or tarball (experimental). VERIFIED: [dawndl](https://dawn.gg/download). The download page and Homebrew offer only an Apple Silicon build, while another page says Intel Macs work too: [dawnmods](https://dawn.gg/minecraft-mod-launcher). Intel support is UNVERIFIED
- Official Aternos integration. VERIFIED: [dawnaternos](https://dawn.gg/aternos)
- Sends a launch report and a short crash summary without asking each time. VERIFIED: [dawnpriv](https://dawn.gg/privacy)
- Opens when the user signs in to Windows, unless turned off. VERIFIED: [dawndl](https://dawn.gg/download)
- Says testers saw about 27 percent more FPS in single player and 30 percent more on servers. No method is given, so the result is UNVERIFIED: [dawnpvp](https://dawn.gg/pvp-client)
- **Position:** targets PvP and casual players. Its default autostart, ads and telemetry are easy to contrast with.

### X Minecraft Launcher (XMCL)

VERIFIED at [Voxelum/x-minecraft-launcher](https://github.com/Voxelum/x-minecraft-launcher).

- 1,754 stars, MIT. The widest feature list of the established launchers: Bedrock on Windows, peer-to-peer play, server management over SSH, scheduled backups, packwiz export.
- A built-in AI agent with a tool interface can diagnose crashes and run a batch mod bisect. It was added in pull request 1918: [xmclpr](https://github.com/Voxelum/x-minecraft-launcher/pull/1918), [xmcl/client-crash-diagnosis.md](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-electron-app/main/agent-skills/client-crash-diagnosis.md), [xmcl/registry.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-runtime/agentControl/registry.ts)
- Telemetry can be turned off: [xmcl/setting.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-keystone-ui/src/composables/setting.ts)
- The DeskGap build is about 20 MiB against 138 MiB for Electron, so even Electron projects are moving to system web views.

### GDLauncher Carbon

VERIFIED at [gorilla-devs/GDLauncher-Carbon](https://github.com/gorilla-devs/GDLauncher-Carbon).

- BUSL-1.1: the source is public, but it is not open source until each version turns GPL-3.0 after four years: [carbon/LICENSE](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/LICENSE). **Do not copy code.**
- The import list is the widest found: [carbon/importer](https://github.com/gorilla-devs/GDLauncher-Carbon/tree/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/importer)
- World map viewer and level tools: [carbon/world_map](https://github.com/gorilla-devs/GDLauncher-Carbon/tree/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/world_map)
- 360 MB macOS download, no Windows or Linux ARM build.

### Conic

VERIFIED at [conic-apps/launcher](https://github.com/conic-apps/launcher).

- Mirrored on Gitee: [conicgitee](https://gitee.com/OakChaser/conic-launcher). 19 stars on GitHub. All releases are alpha.
- Has builds for ARM on all three systems, with installers of 13 to 19 MiB. The most even packaging found.
- World map with seed maps, multiplayer tunnel, play statistics and crash rules ported from HMCL: [conic/analyzer.rs](https://github.com/conic-apps/launcher/blob/a0a981041387469eca1f6bb17c1f650ea07a0630/crates/launch/src/crash/analyzer.rs)
- Import crate: [conic/README.md](https://github.com/conic-apps/launcher/blob/a0a981041387469eca1f6bb17c1f650ea07a0630/crates/instance-import/README.md)

### ATLauncher

VERIFIED at [ATLauncher/ATLauncher](https://github.com/ATLauncher/ATLauncher).

- Can create and run local servers, including Paper and Purpur.
- Exports to CurseForge, mrpack, both at once, or MultiMC: [atl/InstanceExportFormat.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/data/InstanceExportFormat.java)
- Instance backups in several modes: [atl/BackupMode.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/data/BackupMode.java)
- `--disable-analytics` and `--launch` flags: [atl/App.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/App.java)

### CurseForge app

- Windows, macOS and Linux. Standalone or inside Overwolf. VERIFIED: [cfdl](https://www.curseforge.com/download/app), [cfflat](https://flathub.org/apps/com.overwolf.curseforge)
- Ads. A subscription from $2.50 per month removes them. VERIFIED: [cfdl](https://www.curseforge.com/download/app)
- Heaviest of the content launchers on macOS after Dawn and GDLauncher.

### Official launcher

- Java, Bedrock and Dungeons. Microsoft account only. No mod support. VERIFIED: [mcdl](https://www.minecraft.net/en-us/download)
- Profiles can share one game folder, which is the main source of broken installs. The shape is in `importers.md`, section 8.

### Lunar Client

- Proprietary client with its own launcher, cosmetics store, Lunar+ subscription, Hosted Worlds and a replay editor. Windows 10+, macOS 13+, Linux AppImage. VERIFIED: [lunar](https://www.lunarclient.com/download)
- The "ow" in its macOS file name may mean Overwolf. UNVERIFIED

### Newcomers

**Millida.** VERIFIED at [millida/launcher](https://github.com/millida/launcher). The closest rival: same stack as Pumice, created 2026-08-01, several releases a week.

- Automatic bisect with unattended launches. It says 40 mods take at most six launches: [millida/bisect.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/content/bisect.rs), [millida/bisectAuto.ts](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src/lib/bisectAuto.ts)
- Tuning from RAM, GPU type, free memory and a table of heavy mods, with reasons shown: [millida/tuning.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/game/tuning.rs)
- "Put back what worked": keeps the mods of the last good run through hard links: [millida/goodrun.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/game/goodrun.rs)
- Per-build snapshots of mods, config, resource packs and shader packs, keeping 10 automatic and 20 manual: [millida/milli_local.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/profiles/milli_local.rs), [millida/SnapshotsTab.tsx](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src/components/build/SnapshotsTab.tsx)
- Times each launch stage, not each mod: [millida/launch_perf.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/game/launch_perf.rs)
- Records gameplay clips: [millida/mod.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/rewind/mod.rs)
- Weak points: Russian-first community, no Windows ARM, 70 MiB installer, telemetry on, and a companion mod is needed for some features.

**Axolotl.** VERIFIED at [Axolotl-Launcher/Axolotl](https://github.com/Axolotl-Launcher/Axolotl). A Chinese-first fork of the Modrinth App, created 2026-07-13, without ads.

- Interactive dependency graph with zoom, pan and clusters: [axolotl/DependencyGraphModal.vue](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/apps/app-frontend/src/components/instance/dependencies/DependencyGraphModal.vue)
- NBT editor that writes files: [axolotl/NbtEditor.vue](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/apps/app-frontend/src/components/instance/studio/NbtEditor.vue), [axolotl/nbt.rs](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/apps/app/src/api/tools/backend/files/nbt.rs)
- Per-item install history with restore, and deduplicated whole-instance backups: [axolotl/history.rs](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/packages/app-lib/src/resources/history.rs), [axolotl/BackupSettings.vue](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/apps/app-frontend/src/components/ui/instance_settings/BackupSettings.vue)
- Seed map, schematic workshop, skin editor, recipe generator and an MCP server for AI tools: [axolotl/lab](https://github.com/Axolotl-Launcher/Axolotl/tree/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/apps/app-frontend/src/lab)

**Arctic.** VERIFIED at [brksfrb/arctic-launcher](https://github.com/brksfrb/arctic-launcher). Native Rust, very light, bundles its own client mod. Explains crashes in plain language, finds clashes before play, detects unstable hardware, and has a CLI with JSON output: [arctic/crash_conflicts.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/crash_conflicts.rs), [arctic/stability.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/stability.rs), [arctic/commands](https://github.com/brksfrb/arctic-launcher/tree/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-cli/src/commands)

**Pawrinth.** VERIFIED (README) at [pawrinth/README.md](https://github.com/pawmerized/Pawrinth/blob/28f49da78f581af03e3c25f4afc760156d6dbbb3/README.md). The broken-mod search is also in source: [pawrinth/mod_search.rs](https://github.com/pawmerized/Pawrinth/blob/28f49da78f581af03e3c25f4afc760156d6dbbb3/packages/app-lib/src/plus/mod_search.rs). A Windows-only Modrinth fork with CurseForge and Technic. Every update is recorded and can be undone, two instances can be compared, and a guided search finds a broken mod.

**Agora.** VERIFIED at [agora-mc/Agora-Mod-Manager](https://github.com/agora-mc/Agora-Mod-Manager). A mod manager for several games with a strong recovery core.

- Snapshots with a computed diff, and "last known good" after a session of at least 60 seconds: [agora/lkg.rs](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/crates/agora-core/src/lkg.rs), [agora/snapshot.rs](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/crates/agora-core/src/snapshot.rs)
- Three-way merge for pack updates that keeps the user's edits: [agora/pack_merge.rs](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/crates/agora-game-minecraft/src/pack_merge.rs)
- A dependency graph and a recovery timeline exist as components. I found them used only in tests, not in a shipped page: [agora/ContentGraph.tsx](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/desktop/src/features/interactive/visual/ContentGraph.tsx), [agora/RecoveryTimeline.tsx](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/desktop/src/features/interactive/visual/RecoveryTimeline.tsx)

**Kelvin.** VERIFIED at [xponer/kelvin-launcher](https://github.com/xponer/kelvin-launcher). Windows only, one star, no push since July 2026. It is still the only launcher found that measures.

- Boot benchmark, default against its Java 25 ahead-of-time cache: [kelvin/CryoBridge.Prepare.cs](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/launcher/VSpeedLauncher/Core/CryoBridge.Prepare.cs)
- FPS benchmark through PresentMon with average, 1% lows and history: [kelvin/CryoBridge.FpsBench.cs](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/launcher/VSpeedLauncher/Core/CryoBridge.FpsBench.cs)
- Per-mod load time estimated from gaps in `debug.log`. The code comment says "it is not a real profiler": [kelvin/CryoBridge.cs](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/launcher/VSpeedLauncher/Core/CryoBridge.cs)
- Automatic crash bisect, and updates that roll back if the pack does not boot: [kelvin/CryoBridge.Bisect.cs](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/launcher/VSpeedLauncher/Core/CryoBridge.Bisect.cs), [kelvin/CryoBridge.SafeUpdate.cs](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/launcher/VSpeedLauncher/Core/CryoBridge.SafeUpdate.cs)

**Basalt.** VERIFIED at [MegalithOfficial/basalt-launcher](https://github.com/MegalithOfficial/basalt-launcher). Tauri 2, beta, good visual design. Whole-instance snapshots stored by sha256 with zstd compression, a safety copy before each restore, and an automatic one before modpack upgrades: [basalt/mod.rs](https://github.com/MegalithOfficial/basalt-launcher/blob/36b4f165e0bd7a11eec5a6da5d156d5661f8b11a/src-tauri/src/snapshots/mod.rs). Its own dialog says snapshots are still under development. A branch named `feat/gpui-migration` suggests it may leave Tauri. UNVERIFIED

**Kaede.** VERIFIED at [kaede-basement/kaede](https://github.com/kaede-basement/kaede). The one launcher found with a real plugin system for users: zip packages, declared permissions, and `sandbox` or `unrestricted` types. A plugin is disabled when its hash changes: [kaede/EXTENSIONS.md](https://github.com/kaede-basement/kaede/blob/228bc0d6ef7d9241570096f6ae7e40a7cddede0a/docs/EXTENSIONS.md). Useful prior art.

**Others.** VERIFIED

- HMCL: 11,312 stars, aimed mainly at Chinese players. It has an NBT page, but its save method is an empty `TODO`, so it is a viewer: [hmcl/NBTEditorPage.java](https://github.com/HMCL-dev/HMCL/blob/fddc1324c4f91e07fa9237719866c0416a9f33d9/HMCL/src/main/java/org/jackhuang/hmcl/ui/nbt/NBTEditorPage.java)
- Horizon: 16,168 stars. A Rust reimplementation of the game itself, not a mod launcher: [horizon](https://github.com/horizon-rust/horizon). Pawrinth already offers it as a "loader". That it does not run Fabric or NeoForge mods is UNVERIFIED.
- Several new repositories use Prism or Feather in their names and are not from those projects. UNVERIFIED whether they are harmful. Millida's README cites a 2026 report about malware spread through fake Minecraft clients: [hackernews](https://thehackernews.com/2026/08/weedhack-malware-spreads-via-fake.html). I could not open the report, so its figures are UNVERIFIED. Signed builds, published hashes and one clear download page matter.

## 4. How settings sync works

### 4.1 Pandora

VERIFIED: [pandora/syncing.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/backend/src/syncing.rs), [pandora/fs.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/backend/src/fs.rs), [pandora/backend_config.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/schema/src/backend_config.rs)

**Configuration.** One global list, `sync_targets: { files: [], folders: [] }`, in `PandoraLauncher/config.json`. Everything is off by default. The page suggests `options.txt`, `servers.dat`, `command_history.txt` and `hotbar.nbt`, plus folders such as `saves`, `config`, `screenshots`, `resourcepacks`, `shaderpacks`, map-mod data and `schematics`. The user can add any safe relative path. An instance can opt out with `disable_file_syncing`.

**When.** Only just before a launch, and when the switch changes. There is no watcher and nothing runs after the game closes. A change made in instance A reaches B at B's next launch.

| Kind | Mechanism | Merge |
|---|---|---|
| Folders | One real folder, `PandoraLauncher/synced/<path>`. The instance gets an NTFS **junction** on Windows or a **symlink** elsewhere | None. It links only if the instance's folder is missing or empty. A folder with content is reported as "cannot sync" |
| Files, except `options.txt` | **Copy** of the newest version among all participating instances, by the later of created and modified time. Reflink where possible, otherwise a full copy. Never a hard link | None. The newest whole file wins, so a server added in one instance can be lost |
| `options.txt` | Rebuilt for each launch and written atomically to the instance and to `synced/fallback_options.txt` | **Per key.** Start from the fallback, then apply every instance's file from oldest to newest. The last touched file wins each key |

**Limits of the `options.txt` merge.**

- The `version` key is merged like any other. Renamed and retyped keys are not handled, so mixing 1.12 and 1.21 can corrupt key bindings.
- `resourcePacks` and `incompatibleResourcePacks` from other instances are dropped. They can still leak in from the fallback file, which is the last combined result.
- Every key is shared. There is no choice per setting and no view of conflicts.
- The order of keys is lost, because a hash map is used.
- Time decides the winner per file, not per key. Launching an instance rewrites its file, so it becomes "newest" even if the player changed nothing.

**Separate from sync:** the content store at `contentlibrary/<first two hex>/<sha1>.<ext>` reflinks, hard links or copies mod files into instances.

### 4.2 Modrinth App

VERIFIED: [modrinth/synced_options](https://github.com/modrinth/code/tree/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/api/instance/synced_options)

- Each instance keeps its own `options.txt`. Only settings the user selected are written.
- A catalog maps each setting across game versions, with renames and type changes: [modrinth/README.md](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/api/instance/synced_options/game_options/catalog/README.md)
- Unknown keys are kept as "external" and can be turned off one by one.
- A watcher imports changes. A hash checkpoint ignores the app's own writes. The latest save wins.
- Modpack defaults, comments and unselected settings are left alone. A linked `options.txt` is refused.
- Command history, servers and hotbars use a symlink, then a hard link, then a copy.
- A game settings editor names the mod behind each key binding and warns about conflicts.

### 4.3 Others

VERIFIED

| Launcher | Method | Source |
|---|---|---|
| Millida | Three-way per key: shared copy, instance, and a saved base, so only keys the game changed go back. Skips `version`, checks key-binding format, takes back on exit | [millida/common_share.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/game/common_share.rs) |
| Agora | Per key, opt-in per instance, taken back after the game closes. Shared folders use junctions | [agora/shared_settings.rs](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/crates/agora-core/src/shared_settings.rs), [agora/shared_folder.rs](https://github.com/agora-mc/Agora-Mod-Manager/blob/a092463efcddd57179f9cc12b8974d1c8594d282/crates/agora-core/src/shared_folder.rs) |
| Arctic | Newest copy wins, converted between versions, with a backup file | [arctic/shared.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/shared.rs) |
| Dawn | "Auto-sync groups" folder exists. Rules unknown | UNVERIFIED beyond the folder: [brewdawn](https://formulae.brew.sh/cask/dawn) |

### 4.4 Recommendation

- Use a **three-way merge per key with a saved base**, as Millida does, plus a **version catalog**, as Modrinth does.
- Take changes back when the game exits, and again before the next launch in case the exit was missed. Millida's code comments describe both bugs that led to this.
- Never sync `version`, `resourcePacks`, `incompatibleResourcePacks` or `lastServer` as plain keys.
- Merge `servers.dat` by address. Do not copy the whole file.
- Use junctions for folders on Windows: symlinks need Developer Mode or administrator rights. Offer to merge a folder with content, which Pandora refuses to do.
- Warn before sharing `saves` across game versions, because opening a world in a newer version upgrades it.

## 5. Published RAM and startup numbers

**No rigorous, reproducible comparison of launchers was found.** The claims that exist:

| Claim | Tag | Source |
|---|---|---|
| Prism "uses ~80MB RAM" | UNVERIFIED: a competitor's page, no method | [carbon/best-minecraft-launcher.astro](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/apps/website/src/pages/[locale]/best-minecraft-launcher.astro) |
| GDLauncher's own comparison says it is not lightweight in RAM and Prism is | VERIFIED as published | [gdlvs](https://gdlauncher.com/vs/prismlauncher) |
| Modrinth App idles near 150 MB | UNVERIFIED: search snippets, not on the vendor page | [mrapp](https://modrinth.com/app) |
| Modrinth asks users to report use of "around 500+mb" as suspicious | VERIFIED as published in 0.20.x notes | [mrrel](https://github.com/modrinth/code/releases) |
| Kelvin's UI releases about 450 MB when suspended during play | VERIFIED (README) | [kelvin/README.md](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/README.md) |
| All the Mods 10, 479 mods, boot to menu: 145 s by default, 85 s with a Java 25 ahead-of-time cache. The repository tagline says about 32 percent instead of 41 | VERIFIED (README), one machine | [kelvin/README.md](https://github.com/xponer/kelvin-launcher/blob/8d7393340fa8c3132b9feed757cb1de0e906559b/README.md) |
| Kaede: each extra window adds 30 MB | VERIFIED (README) | [kaede/README.md](https://github.com/kaede-basement/kaede/blob/228bc0d6ef7d9241570096f6ae7e40a7cddede0a/docs/README.md) |
| QuantumLauncher is "lighter than the vanilla launcher" and Task Manager | UNVERIFIED: a screenshot, no method | [quantum](https://github.com/Mrmayman/quantumlauncher/releases/tag/v0.5.1) |
| Older feature comparison by a user, November 2024, no performance data | VERIFIED | [mick](https://mick235711.github.io/2024/11/26/minecraft-launcher-comparison) |

**Opportunity.** Publish a small open benchmark: idle RAM of all processes, including WebView2 or WebKit children, cold start to an interactive window, and CPU while the game runs. Give the script, the machine and raw data. Count child processes, or the result will not be credible for a Tauri app.

## 6. What users dislike today

Short list of openings that follow from the facts above. The facts are VERIFIED; the reading is an opinion.

- Ads and telemetry in the two launchers with the largest catalogs.
- The one with the best tools (Prism) explains nothing when a game crashes.
- The best crash analysis of a large launcher sends the log to a third party.
- Advanced recovery features live in projects with 1 to 106 stars, or in Chinese-first and Russian-first ones.
- Downloads of 140 to 410 MB remain common.

## 7. Gaps: what nobody ships

### 7.1 The ideas in the brief, checked

I searched the source of 18 open launchers: Prism, MultiMC, Modrinth, Pandora, XMCL, GDLauncher Carbon, ATLauncher, HMCL, Conic, BlockHelm, Millida, Axolotl, Arctic, Pawrinth, Agora, Kelvin, Basalt and Kaede. I also searched GitHub code and repositories.

| Idea | Status | Evidence |
|---|---|---|
| Mod bisect for crashes | **Shipped** | Millida and Kelvin are automatic, Agora and Pawrinth guided, XMCL through an AI agent. Stand-alone tool: [modbisect](https://github.com/Qendolin/mod-bisect-tool). Sources in section 3. VERIFIED |
| Hardware-aware tuning | **Shipped** | Millida uses GPU type, free RAM and a heavy-mod table. Modrinth uses RAM tiers. Fabric mod: [rigtune](https://github.com/chaotix345/rigtune). VERIFIED |
| Content store with links | **Shipped** | Modrinth, Pandora, Millida, XMCL, Agora. VERIFIED |
| Version-aware settings sync | **Shipped** | Modrinth, Arctic. VERIFIED |
| Snapshots and rollback | **Shipped, basic** | Basalt, Axolotl, Agora, Millida, Pawrinth. Diff in Agora only. VERIFIED |
| Dependency graph view | **Shipped once** | Axolotl. Agora has the parts. VERIFIED |
| Per-mod startup time | **Shipped once, as a rough estimate** | Kelvin, from log gaps. In-game tools exist: [lprof](https://www.curseforge.com/minecraft/mc-mods/loading-profiler), [stopwatch](https://www.curseforge.com/minecraft/mc-mods/stopwatch), [taskmgr](https://modrinth.com/mod/taskmanager), [argentum](https://github.com/GanichGG/Argentum). VERIFIED |
| Performance comparison between sessions | **Partly shipped** | Kelvin compares two boot modes and keeps FPS history. RigTune compares one setting inside the game. No launcher found compares two mod sets or two configs. VERIFIED |
| NBT editor | **Shipped once** | Axolotl writes. HMCL only views. ChaorticLauncher claims one: [chaortic](https://github.com/RIP-SpeedOfLife/ChaorticLauncher), UNVERIFIED |
| Launcher plugins | **Shipped once at small scale** | Kaede. None in a widely used launcher. VERIFIED |
| Resource pack merging | **Not found anywhere** | Matches in Modrinth-based code only merge the *order* of packs in `options.txt`. VERIFIED search |

### 7.2 Shortlist of ideas not found anywhere

For each, the claim "not found" is a VERIFIED search result, and "nobody ships it" is UNVERIFIED by nature.

1. **Resource pack merge with preview.** Combine several packs into one, show each file conflict, choose the winner per texture, and merge the JSON files that packs overwrite by accident (`sounds.json`, language files, atlases, item models).
   *Against:* the game already layers packs, so the gain is mostly in conflicts, sharing and load time.

2. **"What will this break in my worlds?"** Before removing or changing a mod, scan the palettes and entity ids in region files and report "this mod's blocks are in 214 chunks of World X". Offer a backup or a cancel.
   *Evidence:* no code found that links a world's contents to a mod's namespace. *Against:* large worlds need an incremental index.

3. **Mixin conflict map before launch.** Read the mixin configs and target classes from each jar, and show which mods change the same method, with a higher rank for `@Overwrite` and `@Redirect`.
   *Evidence:* every mixin check found (Arctic, Millida, XMCL, Agora) reads a crash log *after* the failure. *Against:* most overlaps are harmless, so it must rank and never alarm.

4. **Bisect over history, not over mods.** "It worked on Tuesday." Walk the instance timeline, including configs, options, loader and Java changes, and find the change that broke it.
   *Evidence:* every bisect found splits the current mod list. None covers configs or past states.

5. **A/B lab for any change.** Run A and B in alternating order on the same world, several times, and report the difference with its noise: boot time, average FPS, 1% lows, memory. The output is a sentence: "Mod X costs 4 s of boot, plus or minus 1 s, and has no visible effect on FPS."
   *Evidence:* Kelvin is closest and covers only boot mode. Nothing found states uncertainty in a launcher.

6. **Measured startup attribution.** A small Java agent or Flight Recorder session gives real time per mod across entry points, mixins and resource reload, on Fabric, Forge and NeoForge.
   *Evidence:* Kelvin's estimate undercounts quiet mods by its own comment. *Against:* costs real engineering per loader.

7. **Timeline with branches.** Every change becomes a point with a diff. "Fork from here" creates a new instance that shares files through the store. Restore, compare and share a point as a pack.
   *Evidence:* the parts exist apart: diff in Agora, history in Pawrinth, dedupe in Basalt. No branching found.

**Best combination to own: 4, 5 and 7 on one shared base.** The content store makes snapshots nearly free, the timeline gives the history, and the bisect and A/B runner are two ways to walk it. Copying one of them is easy. Copying the base under all three is not.

### 7.3 Claims to avoid in marketing

- "First launcher with mod bisect, snapshots, dependency graph or shared storage." False, see 7.1.
- "Only lightweight Rust launcher." False.
- "Lightest launcher." Unproven until section 5's benchmark exists. Conic, Agora, Kaede and QuantumLauncher are smaller downloads than most Tauri apps.

## 8. Open questions

All UNVERIFIED:

- Real RAM and startup of every launcher. Nothing was run.
- Offline account rules in ATLauncher, and Java management in the CurseForge app, Conic and Lunar.
- Exact behaviour of Dawn's sync groups and its profile format.
- The GamesBeat details of the InPvP purchase. The full article was not opened.
- Why Basalt has a GPUI branch, and whether Kelvin is abandoned.
- Whether Agora's graph and timeline are reachable in the released app.
