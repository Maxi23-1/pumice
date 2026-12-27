# Importers: on-disk formats of other launchers

Research date: 2026-12-27.

**How to read the tags**

| Tag | Meaning |
|---|---|
| VERIFIED | Read in the launcher's own source at the linked commit, or in the source of another launcher's importer for it (then marked "importer source") |
| VERIFIED (local) | Shape also seen in a real install on a Windows 11 machine. Only key names and types were kept |
| UNVERIFIED | From documentation gaps, conventions or memory. Test with a real install before relying on it |

A tag at the head of a section covers every line in it unless a line has its own tag. Examples are trimmed and use placeholders. "App data" means `%APPDATA%` on Windows, `~/Library/Application Support` on macOS and `$XDG_DATA_HOME` (default `~/.local/share`) on Linux, unless a row says otherwise.

## 0. Cheat sheet

| Launcher | Detect by | Instance list | Instance metadata | Game directory | Loader keys |
|---|---|---|---|---|---|
| Prism | `prismlauncher.cfg` | subfolders of `InstanceDir` and `AdditionalInstanceDirs` | `instance.cfg` (INI) + `mmc-pack.json` | `minecraft/`, or `.minecraft/` if only that exists | `components[].uid` + `version` |
| MultiMC | `multimc.cfg` | subfolders of `InstanceDir` | same two files | same | same |
| ATLauncher | `configs/ATLauncher.json` | `instances/*/instance.json` | `instance.json` | the instance folder itself | `launcher.loaderVersion.type` + `.version` |
| GDLauncher (legacy) | `gdlauncher_next/instances` | `instances/*/config.json` | `config.json` | the instance folder itself | `loader.loaderType`, `loader.loaderVersion`, `loader.mcVersion` |
| GDLauncher Carbon | `gdl_conf.db` | `instances/*/instance.json` | `instance.json` | `instance/` subfolder | `game_configuration.version.modloaders[]` |
| Modrinth App | `app.db` | SQLite | `instances` + `instance_content_sets` (new) or `profiles` (old) | `profiles/<path>/` | `loader`, `loader_version` |
| CurseForge app | `minecraftinstance.json` in a subfolder | `Instances/*` | `minecraftinstance.json` | the instance folder itself | `baseModLoader.name` |
| Official | `launcher_profiles.json` | `profiles` map | same file + `versions/<id>/<id>.json` | `gameDir`, default the root | `lastVersionId`, then `inheritsFrom` |
| XMCL | `instances.json` | `instances[]` paths | `instance.json` | the instance folder itself | `runtime.*` |
| FTB App | `.ftba/instances` | `instances/<uuid>` | `instance.json` | the instance folder itself | `modLoader` |
| Technic | `installedPacks` | `installedPacks` map | `installedPacks` + `bin/version.json` | `modpacks/<slug>/` | from `bin/version.json` or `bin/modpack.jar` |
| Pandora | `PandoraLauncher/instances` | `instances/*/info_v1.json` | `info_v1.json`, `stats_v1.json` | `.minecraft/` | `loader`, `preferred_loader_version` |
| Lunar, Feather | their mod folders | n/a | n/a | the shared official `.minecraft` | folder name |

### Play time and timestamps

Every launcher uses different units. Convert to seconds and to epoch milliseconds on import.

| Launcher | Total play time | Last played |
|---|---|---|
| Prism, MultiMC | `totalTimePlayed`, seconds | `lastLaunchTime`, epoch ms |
| ATLauncher | none (`numPlays` counts launches) | `lastPlayed`, instant |
| GDLauncher legacy | `timePlayed`, **minutes** | `lastPlayed`, epoch ms |
| GDLauncher Carbon | `seconds_played`, seconds | `last_played`, RFC 3339 |
| Modrinth App | `submitted_time_played` + `recent_time_played`, seconds | `last_played`, epoch seconds |
| CurseForge | none (`playedCount` counts launches) | `lastPlayed`, ISO 8601 |
| XMCL | `playtime`, ms | `lastPlayedDate`, epoch ms |
| FTB App | `totalPlayTime`, ms | `lastPlayed`, epoch seconds |
| Pandora | `total_playtime_secs`, seconds | `last_played_unix_ms`, epoch ms |

Units are VERIFIED from the sources in each section below.

### Rules for every importer

1. **Never read credential stores.** They are not needed. Skip `accounts.json`, `launcher_accounts*.json`, `*msa*`, and the Modrinth tables `minecraft_users`, `modrinth_users`, `minecraft_device_tokens`.
2. **Copy, do not link, by default.** Saves and configs are rewritten in place, so a hard link would let two launchers edit one file. Reflinks are safe where the file system has them.
3. **Resolve links before copying.** Prism, XMCL, Pandora and Modrinth all put links inside instances. Do not follow a link that leaves the instance root without telling the user.
4. **Open SQLite read-only on a copy**, together with its `-wal` and `-shm` files, or recent changes are missing.
5. **Treat names and paths as untrusted.** Reject absolute paths, `..`, reserved Windows names and trailing dots.
6. **Do not import commands silently.** `PreLaunchCommand`, `wrapper_command`, `preExecuteCommand` and custom Java arguments run code. Show them and ask.
7. **Tolerate unknown and missing keys.** Most of these files have changed between versions.

---

## 1. Prism Launcher

VERIFIED at 12.x development head.

### 1.1 Locations

| OS | Default data root |
|---|---|
| Windows | `%APPDATA%\PrismLauncher` |
| macOS | `~/Library/Application Support/PrismLauncher` |
| Linux | `~/.local/share/PrismLauncher` |
| Flatpak | `~/.var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher` |
| Snap | `$SNAP_USER_COMMON` |

- Overrides, in order of interest: `--dir`, the `PRISMLAUNCHER_DATA_DIR` environment variable, then portable mode. Portable means a `UserData/` folder or a `portable.txt` file next to the executable. Source: [prism/Application.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/Application.cpp)
- `prismlauncher.cfg` holds `InstanceDir` (default `instances`), `IconsDir` (`icons`), `CentralModsDir` (`mods`), `JavaDir` (`java`), `SkinsDir` and `TemplateDir`. Paths may be relative to the data root. Source: [prism/Application.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/Application.cpp)
- **New in 12.0.0:** `AdditionalInstanceDirs`, a JSON array stored as a string. Instances can live in several folders. Source: [prism/Application.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/Application.cpp)
- The Flatpak path follows the Flatpak convention for that app id. UNVERIFIED on a real Flatpak install.

### 1.2 `instgroups.json`

- Up to 11.1.1 it is in `<InstanceDir>/instgroups.json`. From 12.0.0 it is in `<data root>/instgroups.json`, and the old file is migrated. Read the new location first, then the old. Source: [prism/InstanceList.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/InstanceList.cpp)

```json
{
  "formatVersion": "1",
  "groups": {
    "<Group name>": { "hidden": false, "icon": "<icon key, 12.0+>", "instances": ["<instance folder name>"] }
  },
  "ungrouped": { "hidden": false }
}
```

### 1.3 Instance folder

```
instances/<id>/
  instance.cfg
  mmc-pack.json
  patches/<uid>.json        custom or edited components
  minecraft/  or  .minecraft/
```

- Use `.minecraft` only if it exists and `minecraft` does not. Source: [prism/MinecraftInstance.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/minecraft/MinecraftInstance.cpp)
- Icons are `<IconsDir>/<iconKey>.<ext>`. If no file matches, `iconKey` names a built-in icon.

### 1.4 `instance.cfg`

QSettings-style INI with a `[General]` section and `ConfigVersion=1.3`. Versions 1.1 and 1.2 are older. A file with no section and no `ConfigVersion` is the MultiMC style, with `\n`, `\t` and `\#` escapes. Sources: [prism/INIFile.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/settings/INIFile.cpp), [prism/BaseInstance.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/BaseInstance.cpp), [prism/MinecraftInstance.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/minecraft/MinecraftInstance.cpp)

```ini
[General]
ConfigVersion=1.3
InstanceType=OneSix
name=<display name>
iconKey=default
notes=<text>
lastLaunchTime=<epoch ms>
totalTimePlayed=<seconds>
lastTimePlayed=<seconds>
OverrideMemory=true
MinMemAlloc=512
MaxMemAlloc=4096
OverrideJavaLocation=false
JavaPath=
OverrideJavaArgs=false
JvmArgs=
ManagedPack=true
ManagedPackType=modrinth
ManagedPackID=<project id>
ManagedPackVersionID=<version id>
```

| Group | Keys |
|---|---|
| Memory (MiB) | `OverrideMemory`, `MinMemAlloc`, `MaxMemAlloc` |
| Java | `OverrideJavaLocation`, `JavaPath`, `OverrideJavaArgs`, `JvmArgs`, `AutomaticJava` |
| Commands | `OverrideCommands`, `PreLoadCommand`, `PreLaunchCommand`, `WrapperCommand`, `PostExitCommand` |
| Window | `OverrideWindow`, `LaunchMaximized`, `MinecraftWinWidth`, `MinecraftWinHeight` |
| Environment | `OverrideEnv`, `Env` (JSON) |
| Performance | `OverridePerformance`, `EnableFeralGamemode`, `EnableMangoHud`, `UseDiscreteGpu`, `UseZink` |
| Natives | `OverrideNativeWorkarounds`, `UseNativeOpenAL`, `CustomOpenALPath`, `UseNativeGLFW`, `CustomGLFWPath`, `UseNativeSDL`, `CustomSDLPath` |
| Auto-join | `JoinServerOnLaunch`, `JoinServerOnLaunchAddress`, `JoinWorldOnLaunch` |
| Pack link | `ManagedPack`, `ManagedPackType` (`modrinth`, `flame`, `atlauncher`, ...), `ManagedPackID`, `ManagedPackName`, `ManagedPackVersionID`, `ManagedPackVersionName`, `ManagedPackURL` |
| Other | `linkedInstances`, `shortcuts`, `uuid`, `UseAccountForInstance`, `InstanceAccountId` |

A value only applies when its `Override*` key is true. Do not import `InstanceAccountId`.

### 1.5 `mmc-pack.json`

```json
{
  "formatVersion": 1,
  "components": [
    { "uid": "org.lwjgl3", "version": "3.3.3", "dependencyOnly": true, "cachedName": "LWJGL 3" },
    { "uid": "net.minecraft", "version": "1.21.1", "important": true,
      "cachedRequires": [ { "uid": "org.lwjgl3", "suggests": "3.3.3" } ] },
    { "uid": "net.neoforged", "version": "21.1.200",
      "cachedRequires": [ { "uid": "net.minecraft", "equals": "1.21.1" } ] }
  ]
}
```

Other optional keys are `disabled`, `cachedVersion`, `cachedConflicts` and `cachedVolatile`. Source: [prism/PackProfile.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/minecraft/PackProfile.cpp)

| `uid` | Meaning |
|---|---|
| `net.minecraft` | Minecraft version |
| `net.fabricmc.fabric-loader` | Fabric Loader |
| `net.fabricmc.intermediary` | Fabric mappings, derived, ignore |
| `org.quiltmc.quilt-loader` | Quilt Loader |
| `net.neoforged` | NeoForge |
| `net.minecraftforge` | Forge |
| `com.mumfrey.liteloader` | LiteLoader |
| `org.lwjgl`, `org.lwjgl3` | LWJGL, derived, ignore |

All of these are VERIFIED against the live index: [prismmeta](https://meta.prismlauncher.org/v1/index.json). The index also lists Java runtimes: `net.minecraft.java`, `com.azul.java`, `net.adoptium.java`, `com.ibm.java`.

If `patches/<uid>.json` exists the component was customised. Warn, because the version number alone does not reproduce it.

### 1.6 Mod metadata

Prism stores packwiz-style files in `mods/.index/<slug>.pw.toml`. Source: [prism/Packwiz.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/40dc36e340238f6966c5f343d2ecd05712079fbc/launcher/modplatform/packwiz/Packwiz.cpp). Import them: they give project and version ids without a hash lookup.

```toml
name = "<mod>"
filename = "<file>.jar"
side = "both"
x-prismlauncher-loaders = ["fabric"]
x-prismlauncher-mc-versions = ["1.21.1"]
x-prismlauncher-release-type = "release"

[download]
mode = "url"
url = "https://<cdn>/<file>.jar"
hash-format = "sha512"
hash = "<hex>"

[update.modrinth]          # or [update.curseforge] with file-id and project-id
mod-id = "<project id>"
version = "<version id>"
```

CurseForge entries use `mode = "metadata:curseforge"` and have no direct `url`.

---

## 2. MultiMC

VERIFIED unless marked.

- **Portable by design.** Data sits next to the executable. On macOS it is a `Data` folder found relative to the app bundle. Sources: [multimc/Application.cpp](https://github.com/MultiMC/Launcher/blob/b56ab2ebed03c8e33ed8829b3fc1d24b8df332b5/launcher/Application.cpp)
- Linux packages usually use `~/.local/share/multimc`. UNVERIFIED.
- Config file is `multimc.cfg`. Groups are always in `<InstanceDir>/instgroups.json`, with no `icon` key. Source: [multimc/InstanceList.cpp](https://github.com/MultiMC/Launcher/blob/b56ab2ebed03c8e33ed8829b3fc1d24b8df332b5/launcher/InstanceList.cpp)
- `instance.cfg` is the older INI with no section header. `mmc-pack.json` is the same format. The component ids are the same, without the Java ones: [mmcmeta](https://meta.multimc.org/v1/index.json)
- Extra old keys: `OverrideJava`, `IntendedVersion`, `MinecraftVersion`, `LWJGLVersion`, `ForgeVersion`. Very old instances have no `mmc-pack.json` and only these.
- There is no fixed location, so ask for the folder. The Modrinth App also probes likely places (home, Desktop, Downloads, `C:\MultiMC`, Program Files). VERIFIED (importer source): [modrinth/mmc.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/api/pack/import/mmc.rs)
- MultiMC is being revived with a new updater and planned Java management ([mmcnew](https://multimc.org/posts/a-new-start.html)), so expect new keys during 2027.

---

## 3. ATLauncher

VERIFIED unless marked.

| Setup | Root |
|---|---|
| Any | `--working-dir`, else the working directory (Windows, macOS) or the jar's folder (Linux) |
| Windows installer | `%APPDATA%\ATLauncher` |
| Linux deb, rpm | `${XDG_DATA_HOME:-~/.local/share}/atlauncher` |
| Flatpak | `~/.var/app/com.atlauncher.ATLauncher/data/` UNVERIFIED |
| macOS | next to or inside the app bundle, or chosen by the user UNVERIFIED |

Sources: [atl/App.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/App.java), [atl/FileSystem.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/FileSystem.java), [atl/installer.iss](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/packaging/windows-setup/installer.iss), [atl/atlauncher](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/packaging/linux/deb/atlauncher)

`instances/<SafeName>/instance.json` is a **full Mojang version JSON** with two additions, `uuid` and `launcher`. Sources: [atl/Instance.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/data/Instance.java), [atl/InstanceLauncher.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/data/InstanceLauncher.java)

```json
{
  "id": "1.21.1",
  "javaVersion": { "component": "java-runtime-delta", "majorVersion": 21 },
  "libraries": [], "arguments": {}, "mainClass": "<class>",
  "uuid": "<uuid>",
  "launcher": {
    "name": "<display name>",
    "pack": "<pack name>",
    "version": "<pack version>",
    "loaderVersion": { "version": "0.16.5", "rawVersion": "0.16.5", "recommended": false, "type": "Fabric" },
    "requiredMemory": 4096,
    "maximumMemory": 6144,
    "javaPath": null,
    "javaArguments": null,
    "vanillaInstance": false,
    "lastPlayed": "<instant>",
    "numPlays": 12,
    "modrinthProject": {}, "modrinthVersion": {},
    "curseForgeProject": {}, "curseForgeFile": {},
    "mods": [
      { "name": "<mod>", "version": "<v>", "file": "<file>.jar", "type": "mods",
        "disabled": false, "userAdded": true,
        "curseForgeProjectId": 0, "curseForgeFileId": 0,
        "modrinthProject": {}, "modrinthVersion": {} }
    ]
  }
}
```

- Minecraft version is the top-level `id`. Loader `type` is one of `Fabric`, `Forge`, `NeoForge`, `Quilt`, `LegacyFabric`, `Paper`, `Purpur`. `Paper` and `Purpur` are servers.
- Older files use `curseModId` and `curseFileId`.
- Game files sit directly in the instance folder. Exclude `instance.json` and `instance.png` (the icon).
- **Disabled mods are moved to `disabledmods/`**, not renamed. Source: [atl/DisableableMod.java](https://github.com/ATLauncher/ATLauncher/blob/085a0253b9f9a4bfcf0b7c543803d17a3cad1cc2/src/main/java/com/atlauncher/data/DisableableMod.java). Import them as disabled mods.
- Commands: `preLaunchCommand`, `postExitCommand`, `wrapperCommand`, active only if `enableCommands` is true.
- Ignore `launcher.account`. Do not open `configs/accounts.json`.

---

## 4. GDLauncher legacy (1.x, "gdlauncher_next")

VERIFIED: [gdl/electron.js](https://github.com/gorilla-devs/GDLauncher/blob/7e5346be21bb67b2b3ebac7103ef3e76e02a558c/public/electron.js), and the shape in Carbon's importer source: [carbon/legacy_gdlauncher.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/importer/legacy_gdlauncher.rs)

| OS | Root |
|---|---|
| Windows | `%APPDATA%\gdlauncher_next` |
| macOS | `~/Library/Application Support/gdlauncher_next` |
| Linux | `~/.config/gdlauncher_next` |

- If `override.data` exists in the root, it is a text file with the real data path.
- The portable build (not Linux) uses `data/` next to the executable.

`instances/<name>/config.json`:

```json
{
  "loader": {
    "loaderType": "forge",
    "loaderVersion": "1.20.1-47.2.0",
    "mcVersion": "1.20.1",
    "source": "curseforge",
    "sourceName": "<pack name>",
    "projectID": 0,
    "fileID": 0
  },
  "timePlayed": 90,
  "lastPlayed": 1700000000000,
  "background": "<icon file name>",
  "javaMemory": 6144,
  "javaArgs": "-XX:+UseG1GC",
  "customJavaPath": "<path>",
  "resolution": { "width": 1600, "height": 900 },
  "mods": []
}
```

- `loaderType` is `vanilla`, `fabric` or `forge`.
- Forge `loaderVersion` may or may not carry the `<mc>-` prefix. Handle both.
- `timePlayed` is in minutes. `javaArgs` can be a string or an array.
- The display name is the folder name.

---

## 5. GDLauncher Carbon (2.x)

VERIFIED. The repository is BUSL-1.1. Facts only; do not copy code from it.

| OS | App data |
|---|---|
| Windows | `%APPDATA%\gdlauncher_carbon` |
| macOS | `~/Library/Application Support/gdlauncher_carbon` |
| Linux | `$XDG_DATA_HOME/gdlauncher_carbon` |

- The runtime folder is `data/` inside it, unless a text file named `runtime_path_override` gives another path. Source: [carbon/runtime_path_override.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/runtime_path_override.rs)
- `gdl_conf.db` (SQLite) has `Instance(id, name, shortpath, favorite, hasPackUpdate, index, groupId, libraryPosition)` and `InstanceGroup(id, name, groupIndex)`. It is only needed for groups and favourites. Source: [carbon/prisma](https://github.com/gorilla-devs/GDLauncher-Carbon/tree/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_repos/prisma)
- Game files are in `instances/<shortpath>/instance/`, one level deeper than in most launchers.

`instances/<shortpath>/instance.json`. Source: [carbon/v1.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/schema/v1.rs)

```json
{
  "_version": "1",
  "name": "<display name>",
  "icon": null,
  "created_at": "<RFC 3339>",
  "updated_at": "<RFC 3339>",
  "last_played": "<RFC 3339 or null>",
  "seconds_played": 5400,
  "modpack": { "platform": "Modrinth", "project_id": "<id>", "version_id": "<id>", "locked": true },
  "game_configuration": {
    "version": { "release": "1.21.1", "modloaders": [ { "type": "Neoforge", "version": "21.1.200" } ] },
    "global_java_args": true,
    "extra_java_args": null,
    "memory": { "min_mb": 1024, "max_mb": 6144 },
    "game_resolution": null
  },
  "pre_launch_hook": null,
  "post_exit_hook": null,
  "wrapper_command": null,
  "notes": ""
}
```

- For CurseForge packs: `{"platform": "Curseforge", "project_id": <int>, "file_id": <int>, "locked": <bool>}`.
- `game_configuration.version` can also be a plain string.
- Loader `type` is `Neoforge`, `Forge`, `Fabric` or `Quilt`. Note the lower-case "f".
- `icon` is a path relative to the instance folder, or null.
- `game_resolution` is null or a string: `standard:1280x720` or `custom:1280x720`.
- `packinfo.json` next to it records what the pack installed.

---

## 6. Modrinth App

VERIFIED, and VERIFIED (local) for the current schema.

| OS | Root |
|---|---|
| Windows | `%APPDATA%\ModrinthApp` |
| macOS | `~/Library/Application Support/ModrinthApp` |
| Linux | `~/.local/share/ModrinthApp` |
| Flatpak | `~/.var/app/com.modrinth.ModrinthApp/data/ModrinthApp` UNVERIFIED path, app id verified |

- `THESEUS_CONFIG_DIR` overrides the root. `settings.custom_dir` in the database moves `profiles/` elsewhere. Source: [modrinth/dirs.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/dirs.rs)
- Very old installs used `com.modrinth.theseus` in the OS config folder, with JSON files. The app still converts them. Source: [modrinth/legacy_converter.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/legacy_converter.rs)
- Top-level folders: `caches`, `launcher_logs`, `meta`, `profiles`, `store`, `synced-options`. VERIFIED (local)
- Game files are directly in `profiles/<path>/`. Disabled files end in `.disabled`.

### 6.1 Two schemas

The table changed in v0.15.0 (2026-06-26). Check with `SELECT name FROM sqlite_master WHERE type='table'`. Migrations: [modrinth/migrations](https://github.com/modrinth/code/tree/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/migrations)

**v0.15.0 and later:**

```sql
SELECT i.path, i.name, i.icon_path, i.created, i.last_played,
       i.submitted_time_played + i.recent_time_played AS seconds_played,
       cs.game_version, cs.loader, cs.loader_version,
       l.link_kind, l.modrinth_project_id, l.modrinth_version_id,
       json(o.overrides) AS overrides
FROM instances i
LEFT JOIN instance_content_sets cs ON cs.id = i.applied_content_set_id
LEFT JOIN instance_links l         ON l.instance_id = i.id
LEFT JOIN instance_launch_overrides o ON o.instance_id = i.id;
```

| Table | Columns to use |
|---|---|
| `instances` | `id`, `path` (unique), `name`, `icon_path`, `applied_content_set_id`, `install_stage`, `created`, `modified`, `last_played`, `submitted_time_played`, `recent_time_played` |
| `instance_content_sets` | `game_version`, `loader`, `loader_version`, `source_kind`, `status` |
| `instance_links` | `link_kind` (for example `unmanaged`), `modrinth_project_id`, `modrinth_version_id`, `shared_instance_*` |
| `instance_groups`, `instance_group_memberships` | group names and members |
| `instance_launch_overrides` | `overrides`, JSONB |
| `instance_files` | `relative_path`, `file_name`, `enabled`, `sha1`, `size`, `missing` |

Override fields are `java_path`, `extra_launch_args` (array), `custom_env_vars` (array of pairs), `memory`, `force_fullscreen`, `game_resolution`, `hooks`, `sandbox` and `visible_tabs`. Source: [modrinth/launch.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/instances/model/launch.rs)

**v0.14.7 and earlier:** one table, `profiles`.

```
path (PK), install_stage, name, icon_path, game_version, mod_loader, mod_loader_version,
groups (JSONB), linked_project_id, linked_version_id, locked, created, modified, last_played,
submitted_time_played, recent_time_played, override_java_path, override_extra_launch_args (JSONB),
override_custom_env_vars (JSONB), override_mc_memory_max, override_mc_force_fullscreen,
override_mc_game_resolution_x, override_mc_game_resolution_y,
override_hook_pre_launch, override_hook_wrapper, override_hook_post_exit
```

### 6.2 Gotchas

- `path` is the folder name and can differ from `name`. VERIFIED (local)
- Loader values are lower-case: `vanilla`, `fabric`, `neoforge`, `forge`, `quilt`. The first three VERIFIED (local).
- `icon_path` is absolute and points into `caches/icons`. VERIFIED (local)
- JSONB columns are binary. Read them through `json()`, which needs SQLite 3.45 or later.
- Import only rows with `install_stage = 'installed'`. Other stages are half-finished. Source: [modrinth/instance_types.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/instance_types.rs)
- `mods/*.jar` can be hard links into `store/content/objects/<xx>/<sha512>`. Never modify them in place. Source: [modrinth/content_store](https://github.com/modrinth/code/tree/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/state/content_store)
- `command_history.txt` and similar files may be links into the synced options folder.

---

## 7. CurseForge app

VERIFIED (importer source) for the parsed keys: [modrinth/curseforge.rs](https://github.com/modrinth/code/blob/40db6f53103793ff08b8b725e09094a7091bba91/packages/app-lib/src/api/pack/import/curseforge.rs), [pandora/curseforge.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/backend/src/launcher_import/curseforge.rs), [carbon/curseforge.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/importer/curseforge.rs). The app is closed source. Other keys were read in a public modpack repository that commits this file: [cfsample](https://github.com/EnigmaticaModpacks/CreateTogether)

| OS | Default |
|---|---|
| Windows | `%USERPROFILE%\curseforge\minecraft\Instances` |
| macOS, Linux | `~/Documents/curseforge/minecraft/Instances` |

- Check both the home folder and Documents on every OS.
- A moved folder is recorded in the app's own settings under `%APPDATA%\CurseForge`. The key is undocumented. UNVERIFIED, so offer a folder picker.

`<Instance>/minecraftinstance.json`:

```json
{
  "name": "<display name>",
  "guid": "<uuid>",
  "gameTypeID": 432,
  "gameVersion": "1.20.1",
  "baseModLoader": {
    "name": "forge-47.2.0",
    "forgeVersion": "47.2.0",
    "type": 1,
    "minecraftVersion": "1.20.1"
  },
  "isVanilla": false,
  "isMemoryOverride": true,
  "allocatedMemory": 6144,
  "javaArgsOverride": null,
  "lastPlayed": "<ISO 8601>",
  "playedCount": 5,
  "profileImagePath": "<absolute path or null>",
  "projectID": 0,
  "fileID": 0,
  "installedModpack": { "thumbnailUrl": "<url>" },
  "installedAddons": [
    { "addonID": 0,
      "installedFile": { "id": 0, "projectId": 0, "fileName": "<file>.jar", "FileNameOnDisk": "<file>.jar",
                         "packageFingerprint": 0, "Hashes": [ { "value": "<hex>" } ] } }
  ]
}
```

- `baseModLoader` null means vanilla. Then use `gameVersion`.
- `baseModLoader.name` patterns: `forge-<v>`, `fabric-<v>-<mc>`, `quilt-<v>-<mc>`, `neoforge-<v>`. Parse the name; use `forgeVersion` as a fallback, which holds the raw version for every loader.
- `type` uses CurseForge's loader enum: 1 Forge, 2 Cauldron, 3 LiteLoader, 4 Fabric, 5 Quilt, 6 NeoForge. Source: [pandora/curseforge.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/schema/src/curseforge.rs)
- Key case is mixed (`FileNameOnDisk`, `Hashes`). Match exactly, and fall back to case-insensitive.
- `installedAddons` gives project and file ids for each mod, so no fingerprint lookup is needed.
- The file can be tens of MB, because `versionJson` and `installProfileJson` are embedded as strings. Parse it as a stream or into a small struct.

---

## 8. Official Minecraft Launcher

VERIFIED: [fabric/LauncherType.java](https://github.com/FabricMC/fabric-installer/blob/a8658d5f56f46e99b7b32868929b5a6354db8d06/src/main/java/net/fabricmc/installer/launcher/LauncherType.java), [fabric/ProfileInstaller.java](https://github.com/FabricMC/fabric-installer/blob/a8658d5f56f46e99b7b32868929b5a6354db8d06/src/main/java/net/fabricmc/installer/client/ProfileInstaller.java). Top-level keys are VERIFIED (local).

| OS | Root |
|---|---|
| Windows | `%APPDATA%\.minecraft` |
| macOS | `~/Library/Application Support/minecraft` (no dot) |
| Linux | `~/.minecraft` |
| Flatpak | `~/.var/app/com.mojang.Minecraft/.minecraft` |
| Snap | `~/snap/minecraft-launcher/current/.minecraft` UNVERIFIED |

Read both `launcher_profiles.json` and `launcher_profiles_microsoft_store.json`. The second belongs to the Microsoft Store version of the launcher.

```json
{
  "profiles": {
    "<profile id>": {
      "name": "<name or empty>",
      "type": "custom",
      "created": "<ISO 8601>",
      "lastUsed": "<ISO 8601>",
      "icon": "Furnace",
      "lastVersionId": "fabric-loader-0.16.5-1.21.1",
      "gameDir": "<path, optional>",
      "javaDir": "<path, optional>",
      "javaArgs": "-Xmx4G",
      "resolution": { "width": 1280, "height": 720 }
    }
  },
  "settings": { "enableSnapshots": false, "enableAnalytics": true, "keepLauncherOpen": false },
  "version": 3
}
```

- `type` is `custom`, `latest-release` or `latest-snapshot`. For the last two, `name` is usually empty and `lastVersionId` is `latest-release` or `latest-snapshot`. Resolve it against the version manifest.
- `icon` is a built-in name or a `data:image/png;base64,` URI.
- `gameDir` missing means the root itself. **Several profiles often share one folder.** Do not copy the root once per profile: group profiles by resolved `gameDir` and ask.
- Loader detection: open `versions/<id>/<id>.json` and read `inheritsFrom` for the Minecraft version. Common ids are `fabric-loader-<v>-<mc>`, `quilt-loader-<v>-<mc>`, `<mc>-forge-<v>` and `neoforge-<v>`. Fall back to the libraries list. VERIFIED (importer source): [carbon/vanilla.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/importer/vanilla.rs)
- Memory is only in `javaArgs` as `-Xmx` and `-Xms`.
- `version` was an integer in the local file. Its value is not documented.
- Older files can contain account data in this same file. Deserialize only `profiles` and `settings`. Never open `launcher_accounts*.json` or `launcher_msa_credentials*`.

---

## 9. X Minecraft Launcher (XMCL)

VERIFIED unless marked.

| OS | App data (settings) |
|---|---|
| Windows | `%APPDATA%\xmcl` |
| macOS | `~/Library/Application Support/xmcl` |
| Linux | `~/.config/xmcl` |
| Flatpak | `~/.var/app/app.xmcl.voxelum/config/xmcl` UNVERIFIED |
| Store version | under `%LOCALAPPDATA%\Packages\<package>\LocalCache\Roaming\xmcl` UNVERIFIED |

- The text file `root` in app data holds the game data path. Source: [xmcl/LauncherApp.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-runtime/app/LauncherApp.ts). The usual value is `.minecraftx` in the home folder, or at the root of another drive: [xmcl/pluginSetup.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-runtime/setup/pluginSetup.ts)
- `instances.json` in app data lists instance folders, which can be anywhere: `{"selectedInstance": "<path>", "instances": ["<path>"], "groups": ["<path>" or {"id","name","color","instances"}]}`. Source: [xmcl/InstanceService.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/xmcl-runtime/instance/InstanceService.ts)

`<instance>/instance.json`. Source: [xmcl/instance.ts](https://github.com/Voxelum/x-minecraft-launcher/blob/5432175703c7e2c583c10f4e1fd1a71aca7e657d/packages/instance/instance.ts)

```json
{
  "name": "<display name>",
  "author": "", "description": "",
  "edition": "java",
  "runtime": { "minecraft": "1.21.1", "forge": "", "neoForged": "21.1.200", "fabricLoader": "", "quiltLoader": "", "optifine": "", "labyMod": "" },
  "java": "<path>",
  "assignMemory": "auto",
  "minMemory": 1024, "maxMemory": 6144,
  "vmOptions": [], "mcOptions": [], "env": {},
  "prependCommand": "", "preExecuteCommand": "",
  "resolution": { "width": 1280, "height": 720, "fullscreen": false },
  "icon": "<url>",
  "upstream": { "type": "modrinth-modpack", "projectId": "<id>", "versionId": "<id>" },
  "creationDate": 0, "lastAccessDate": 0, "lastPlayedDate": 0, "playtime": 0
}
```

- Empty strings mean "not used". The key is `neoForged`, not `neoforge`.
- `edition` can be `bedrock`. Skip those.
- `assignMemory` is `true`, `"auto"` or `false`. Use `minMemory` and `maxMemory` only when it is `true`.
- `upstream.type` can be `modrinth-modpack`, `curseforge-modpack` (`modId`, `fileId`), `ftb-modpack` (`id`, `versionId`) or a peer/server source.
- Mods can be hard or symbolic links into a shared store.

---

## 10. FTB App

VERIFIED: [ftb/AppPaths.java](https://github.com/FTBTeam/FTB-App/blob/926aac530a0dcf457bd85dd17d825a70f5f74dda/subprocess/src/main/java/dev/ftb/app/AppPaths.java), [ftb/InstanceJson.java](https://github.com/FTBTeam/FTB-App/blob/926aac530a0dcf457bd85dd17d825a70f5f74dda/subprocess/src/main/java/dev/ftb/app/data/InstanceJson.java), [ftb/Settings.java](https://github.com/FTBTeam/FTB-App/blob/926aac530a0dcf457bd85dd17d825a70f5f74dda/subprocess/src/main/java/dev/ftb/app/storage/settings/Settings.java)

| OS | Root |
|---|---|
| Windows | `%LOCALAPPDATA%\.ftba` |
| macOS | `~/Library/Application Support/.ftba` |
| Linux | `~/.ftba` |

- Settings are in `storage/settings.json` (older: `bin/settings.json`). The key `instanceLocation` moves the instances folder.
- Category names are in `instances/categories.json`: `[{"uuid", "name"}]`.

`instances/<uuid>/instance.json`:

```json
{
  "uuid": "<uuid>", "id": 0, "versionId": 0,
  "name": "<display name>", "version": "<pack version>",
  "mcVersion": "1.21.1",
  "modLoader": "neoforge-21.1.200",
  "minMemory": 4096, "recMemory": 6144, "memory": 6144,
  "jvmArgs": "", "shellArgs": "", "programArgs": "",
  "embeddedJre": true, "jrePath": null,
  "width": 1920, "height": 1080, "fullscreen": false,
  "categoryId": "<uuid>", "packType": 0,
  "totalPlayTime": 0, "lastPlayed": 0
}
```

- `modLoader` has two styles: `<mc>-forge-<v>` and `neoforge-<v>`. Split on the loader name, not on the first dash. An empty string means vanilla.
- `packType` 0 is an FTB pack, 1 is a CurseForge pack.
- The icon is `.ftbapp/logo`, with a leading type byte (0 png, 1 jpg, 2 gif, 3 webp), or `folder.jpg` in older instances. Exclude `.ftbapp/` from the copy.
- **Memory:** use `memory`. `minMemory` and `recMemory` come from the pack.

---

## 11. Technic Launcher

VERIFIED: [technic/OperatingSystem.java](https://github.com/TechnicPack/LauncherV3/blob/da8a0102f6abc133da8eea379586729d1a2a7473/src/main/java/net/technicpack/utilslib/OperatingSystem.java), [technic/LauncherFileSystem.java](https://github.com/TechnicPack/LauncherV3/blob/da8a0102f6abc133da8eea379586729d1a2a7473/src/main/java/net/technicpack/launcher/io/LauncherFileSystem.java), [technic/InstalledPackStore.java](https://github.com/TechnicPack/LauncherV3/blob/da8a0102f6abc133da8eea379586729d1a2a7473/src/main/java/net/technicpack/launcher/io/InstalledPackStore.java), [technic/InstalledPack.java](https://github.com/TechnicPack/LauncherV3/blob/da8a0102f6abc133da8eea379586729d1a2a7473/src/main/java/net/technicpack/launchercore/modpacks/InstalledPack.java)

| OS | Root |
|---|---|
| Windows | `%APPDATA%\.technic` |
| macOS | `~/Library/Application Support/technic` (no dot) |
| Linux | `~/.technic` |

`installedPacks` is JSON without a file extension:

```json
{
  "installedPacks": {
    "<slug>": { "name": "<slug>", "build": "recommended", "directory": "%MODPACKS%\\<slug>" }
  }
}
```

- `build` is `recommended`, `latest` or a version string.
- `directory` starts with `%MODPACKS%` or `launcher\`, or is an absolute path. Expand the prefix.
- There is no loader field. Read `modpacks/<slug>/bin/version.json`, then `version.json` inside `bin/modpack.jar`. Very old packs are patched jars with no metadata: ask the user.
- Icons are `assets/packs/<slug>/icon.png`.

---

## 12. Pandora

VERIFIED: [pandora/instance.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/schema/src/instance.rs), [pandora/directories.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/backend/src/directories.rs)

Root is `PandoraLauncher` in app data on each OS. If the executable name contains "portable", it is `PandoraLauncher` next to the executable. Source: [pandora/main.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/pandora_launcher/src/main.rs)

```
instances/<name>/
  info_v1.json
  stats_v1.json
  icon.png
  .minecraft/
```

`info_v1.json`:

```json
{
  "minecraft_version": "1.21.1",
  "loader": "fabric",
  "preferred_loader_version": "0.16.5",
  "memory": { "enabled": true, "min": 512, "max": 4096 },
  "jvm_flags": { "enabled": false, "flags": "" },
  "jvm_binary": { "enabled": false, "path": null },
  "wrapper_command": { "enabled": false, "flags": "" },
  "disable_file_syncing": false,
  "group": "<group>"
}
```

- `loader` is `vanilla`, `fabric`, `forge` or `neoforge`. The instance name is the folder name.
- `stats_v1.json`: `total_playtime_secs`, `session_count`, `last_played_unix_ms`.
- Any of these blocks can be missing when it holds default values. Linux options are in `linux_wrapper` (`use_mangohud`, `use_gamemode`, `use_discrete_gpu`, `disable_gl_threaded_optimizations`).
- **Folders inside `.minecraft` can be junctions (Windows) or symlinks into `PandoraLauncher/synced/`.** A naive copy duplicates the shared `saves` once per instance. Detect them and import the shared folder once. Source: [pandora/syncing.rs](https://github.com/Moulberry/PandoraLauncher/blob/736f05c10b406730e5610fbef890a42f3a5f13fe/crates/backend/src/syncing.rs)
- Skip `.<name>.aux.json` files beside mods.
- Do not import `preferred_account`.

---

## 13. Lunar Client, Feather and Dawn

These are not instance launchers. They share the official `.minecraft` for worlds, packs and options, so the official importer already covers the user's data. Only extra mods need work.

| Client | Path | Tag |
|---|---|---|
| Lunar | `~/.lunarclient/profiles/lunar/<version>/mods/fabric-<mc>/*.jar` | VERIFIED (importer source): [millida/client_imports.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/profiles/client_imports.rs), [arctic/clients.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/migrate/sources/clients.rs) |
| Lunar | `~/.lunarclient/settings/launcher.json` with `settings.gameDirectory`, `settings.allocatedMemory` | VERIFIED (importer source): [arctic/clients.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/migrate/sources/clients.rs) |
| Feather | `%APPDATA%\.feather\user-mods\<mc>-fabric\*.jar`, also `~/.feather/user-mods` | VERIFIED (importer source): [millida/client_imports.rs](https://github.com/millida/launcher/blob/f50416e6403844c3570b358972b780d1ba3e8a26/src-tauri/src/engine/profiles/client_imports.rs) |
| Feather | HUD profiles in `.minecraft/feather/configuration/profiles/<name>.json` | VERIFIED (importer source): [arctic/feather.rs](https://github.com/brksfrb/arctic-launcher/blob/27af5b927a77635075454c0637fb02e8d277e70d/crates/arctic-core/src/migrate/hud/feather.rs) |
| Dawn | `~/.dawn`, `~/.dawn/auto-sync/groups/<group>/` | Folder VERIFIED: [brewdawn](https://formulae.brew.sh/cask/dawn). Profile format UNVERIFIED |

**Advice.** Skip Lunar and Feather as launchers in v1, and offer "copy these mods into a new Fabric instance". Never copy the clients' own jars, which are proprietary. For Dawn, tell the user to export a `.mrpack`: its profile format is undocumented. UNVERIFIED that every Dawn profile can be exported this way.

---

## 14. Lower priority

| Launcher | Format | Tag |
|---|---|---|
| HMCL, PCL2 | Work inside `.minecraft`. With version isolation on, the game folder is `versions/<id>/`. HMCL keeps settings in `hmclversion.cfg` (JSON); PCL2 in `versions/<id>/PCL/Setup.ini` | VERIFIED (importer source): [carbon/version_folder.rs](https://github.com/gorilla-devs/GDLauncher-Carbon/blob/68a3c6c5d7661e63a775dc06910c091ac05c2c17/crates/carbon_app/src/managers/instance/importer/version_folder.rs) |
| Axolotl, Pawrinth | Forks of the Modrinth App with their own data folder. The schema is likely close to section 6, with extra tables | Fork VERIFIED: [axolotl/README.md](https://github.com/Axolotl-Launcher/Axolotl/blob/fe618c5da0f0dd1114adbe5ab8d7f4327fbe6093/README.md), [pawrinth/README.md](https://github.com/pawmerized/Pawrinth/blob/28f49da78f581af03e3c25f4afc760156d6dbbb3/README.md). Reuse of the importer UNVERIFIED |
| Horizon | `horizon-launcher/instances.json`: `{"instances": {"<id>": {"name", "version", "played_secs", "last_played"}}}` | VERIFIED (local). It is a separate Rust reimplementation of the game, so there are no mods to import |

HMCL and PCL2 matter for Chinese users: HMCL alone has 11,312 stars. A "version isolation" option in the official importer covers both: treat `versions/<id>/` as the game folder when it contains `mods/`, `saves/` or `options.txt`.

---

## 15. Suggested build order

1. **Prism and MultiMC**: one parser, clean format, the closest audience.
2. **Modrinth App**: two schemas, large user base.
3. **CurseForge**: one JSON file, large user base.
4. **Official launcher**: needs a careful screen for shared folders.
5. **ATLauncher, GDLauncher Carbon, FTB App, XMCL**: about one small parser each.
6. **Technic, GDLauncher legacy, Pandora, HMCL and PCL2 layout**.
7. **Lunar and Feather mods**.

This order is a recommendation, not a measured ranking of user numbers.

### Test fixtures

Generate fixtures from the schemas above rather than copying real installs. Cover at least: a Prism 11 and a Prism 12 group file, a legacy `instance.cfg` with no section, both Modrinth schemas with a `-wal` file, a CurseForge file with a null `baseModLoader`, an official launcher file where three profiles share one `gameDir`, a Pandora instance with a junction in `saves`, and names with `..`, trailing dots, emoji and `CON`.
