# How Pumice compares

Checked on 27 December 2026. What the other launchers do was read in their source code, their release files and
their own websites; **none of them was installed for this table**. The full notes, with a link for every fact, are in
[research/competitors.md](research/competitors.md).

How to read it:

* **yes / no**: read in the source or stated by the project itself.
* **not found**: a search of the source found nothing. That is not proof of absence.
* **(?)**: we could not verify it. Closed launchers cannot be searched.

Something wrong or outdated? Please open an issue: this table is only useful when it is fair.

## Open-source launchers

| | Pumice | Prism 12 | Modrinth App 0.25 | Pandora 6 | XMCL 0.77 | ATLauncher 3.4 |
|---|---|---|---|---|---|---|
| Built with | Rust, Tauri 2, SolidJS | C++, Qt 6 | Rust, Tauri 2, Vue | Rust, GPUI | TypeScript, Electron or DeskGap | Java, Swing |
| Licence | GPL-3.0-or-later | GPL-3.0 | GPL-3.0, branding reserved | MIT | MIT | GPL-3.0 |
| Ads | no | no | yes, a paid plan removes them | no | no | no |
| Telemetry | none | not found | yes, can be turned off | not found | yes, can be turned off | yes, can be turned off |
| Windows ARM build | yes | yes | yes | no | no | runs on Java (?) |
| Loaders | Fabric, Forge, NeoForge, Quilt, OptiFine, and Rust Edition (Horizon) with its own mods | Fabric, Forge, NeoForge, Quilt, LiteLoader | Fabric, Forge, NeoForge, Quilt | Fabric, Forge, NeoForge | those four, OptiFine, LabyMod | those four, Legacy Fabric, Paper, Purpur |
| Where content comes from | Modrinth, CurseForge¹, Hangar, SpigotMC | Modrinth, CurseForge, FTB, ATLauncher, Technic | Modrinth | Modrinth, CurseForge | Modrinth, CurseForge, FTB | ATLauncher, CurseForge, Modrinth, FTB, Technic |
| Offline account | after proving you own the game | after adding a Microsoft account | no | yes | yes | (?) |
| Shared file store | yes | link options on copy | yes | yes | yes | not found |
| Settings shared between instances | per setting, version-aware, three-way merge | no | per setting, version-aware | whole files; `options.txt` per key | not found | not found |
| History with undo | timeline with diffs and branches | not found | only for failed installs | not found | scheduled backups | manual backups |
| Crash explanation | yes, with one-click fixes, offline | exit state only | through mclo.gs | log upload only | yes, plus an AI agent | not found |
| Find the broken mod | yes, over mods and over history | not found | not found | not found | through the AI agent | not found |
| NBT editor | yes, with undo and backups | opens an external tool | not found | not found | not found | not found |
| Merge resource packs | yes, with a conflict preview | not found | not found | not found | not found | not found |
| Local servers | 22 kinds: Paper, Purpur, Leaf, Fabric, Forge, NeoForge, Vanilla, Sponge, Arclight, Mohist, Spigot² and more | not found | paid hosting | not found | local and SSH | yes |
| Tunnels to friends | without an account (e4mc, bore), playit.gg, router port, LAN | not found | not found | not found | (?) | not found |
| Plugins | yes, permissions enforced | not found | not found | not found | not found | not found |
| Command line | full, JSON, plus MCP for assistants | launch, import, server, world | links only | launch | for agents | launch |

¹ Without a key, through a public mirror: see [install.md](install.md#curseforge).
² Spigot is built on your computer with its official BuildTools, because its licence does not allow downloads.

## Everyone else

| | Dawn (was Feather) | CurseForge app | Official launcher | Lunar Client | GDLauncher Carbon |
|---|---|---|---|---|---|
| Open source | no | no | no | no | source available (BUSL) |
| Ads | yes | yes, a paid plan removes them | no | (?) | one banner |
| Adds its own client mod | yes | no | no | yes | no |
| Loaders | Fabric, Forge, NeoForge | Fabric, Forge, NeoForge, Quilt | none | its own client, Fabric mods | Fabric, Forge, NeoForge, Quilt |
| Where content comes from | Modrinth | CurseForge | none | (?) | CurseForge, Modrinth |
| Smallest download we found | 392 MiB (macOS) | 142 MiB (Linux) | 32 MiB, downloads the rest | 140 MiB (macOS) | 161 MiB (Windows) |

## What we could not find anywhere else

We searched the source of 18 open launchers for these. "Could not find" is exactly what it says.

* **Merging resource packs** into one, with a preview of every conflict and a choice for each.
* **World impact check**: before a mod goes away, Pumice says in which of your worlds its blocks and items are, and how many chunks they touch.
* **Compatibility check before launch**: Pumice reads the code of your mods and of the game without starting it, and says which mods will crash or break each other, how sure it is, and what to do about it.
* **Bisect over history**: "it worked on Tuesday". Finds the change that broke the game, including configs, options, loader and Java, not only mods.
* **Lab**: runs two setups of the same instance in turns and reports the difference with its uncertainty.
* **Timeline with branches**: go back, compare, or start a new instance from any past moment without copying files.

## What others do better today

* **Prism** has ten years of edge cases behind it, more pack formats (FTB, ATLauncher, Technic) and packages in most Linux distributions.
* **Modrinth App** knows its own site best, and has hosting and a social side.
* **XMCL** has a region map and SSH servers.
* **QuantumLauncher, Agora and Kaede** are smaller downloads. Pumice does not claim to be the lightest launcher: see [performance.md](performance.md) for what we measured and how to repeat it.
