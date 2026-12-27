# Game metadata, loaders and Java runtimes

Research date: 2026-12-27. Every endpoint below was called on that date with a generic User-Agent.

**Tags**

- **VERIFIED**: observed directly (endpoint response, downloaded file, bytecode, or a command that was run). "VERIFIED (doc)" means a primary document says so, and we did not test it.
- **UNVERIFIED**: background knowledge, a secondary source, or an inference. Test it before relying on it.

**What was not tested:** no Minecraft client was launched. Library resolution, installer output and JVM flags were tested. "The game reaches the title screen" was not, for any version or loader.

Contents: [1 Mojang](#1-mojang-metadata) · [2 Java](#2-java-runtimes) · [3 Loaders](#3-mod-loaders) · [4 OptiFine and shaders](#4-optifine-and-shader-mods) · [5 Horizon](#5-horizon) · [6 Bedrock](#6-bedrock-edition) · [7 Legal](#7-rules-that-bind-the-launcher) · [8 Checklist](#8-implementation-checklist)

---

## 1. Mojang metadata

### 1.1 Version manifest

`GET https://piston-meta.mojang.com/mc/game/version_manifest_v2.json`: VERIFIED

```json
{
  "latest": { "release": "26.4.1", "snapshot": "26.4.1" },
  "versions": [
    {
      "id": "26.4.1",
      "type": "release",
      "url": "https://piston-meta.mojang.com/v1/packages/2e78ccd27d8b41f8450ba452a9d47689ee544578/26.4.1.json",
      "time": "2026-12-17T14:42:22+00:00",
      "releaseTime": "2026-12-17T14:36:40+00:00",
      "sha1": "2e78ccd27d8b41f8450ba452a9d47689ee544578",
      "complianceLevel": 1
    }
  ]
}
```

| Fact | Tag |
| --- | --- |
| 936 versions: 770 `snapshot`, 105 `release`, 35 `old_alpha`, 26 `old_beta`. No other `type` exists. | VERIFIED |
| `latest.snapshot` can equal `latest.release` (it does today). Do not assume it is a snapshot. | VERIFIED |
| `Cache-Control: public, max-age=120`. `ETag` works: `If-None-Match` returns `304`. The ETag is **unquoted** (`0x8DF5C56BFDC0953`), so strict header parsers may reject it. | VERIFIED |
| `time` changes when Mojang re-issues a version JSON (26w14a: released April, `time` = 2026-12-17). `url` and `sha1` change with it. Cache version JSONs by `sha1`, not by ID. | VERIFIED |
| `sha1` is the hash of the version JSON. Verify it. | VERIFIED |
| `complianceLevel: 0` marks versions without the current player-safety features (before 1.16.4-rc1). | VERIFIED value, UNVERIFIED meaning |

### 1.2 Naming and sorting

From 26.1 on, versions are `YY.drop[.hotfix]`. Mojang's rule: year, then release number, then patch number. VERIFIED ([article](https://www.minecraft.net/en-us/article/minecraft-new-version-numbering-system))

| Kind | Pattern | Examples in the manifest |
| --- | --- | --- |
| Release, new | `^\d{2}\.\d+(\.\d+)?$` | `26.1`, `26.1.2`, `26.4.1` |
| Pre-release stages, new | `^\d{2}\.\d+(\.\d+)?-(snapshot\|pre\|rc)-\d+$` | `26.4-snapshot-10`, `26.4-pre-3`, `26.4.1-rc-4` |
| Release, old | `^1\.\d+(\.\d+)?$` | `1.21.11` |
| Pre-release, old | `-pre5`, `-rc3`, and ` Pre-Release 3` **with spaces** | `1.14 Pre-Release 3` |
| Weekly snapshot, old | `^\d{2}w\d{2}[a-z]$` | `25w46a` (the last real one) |

All VERIFIED. Gotchas:

- The last `1.x` version is 1.21.11. There is no 1.22.
- New pre-release IDs use a hyphen before the number (`-rc-4`); old ones do not (`-rc3`).
- IDs contain spaces and dots. Escape them in paths and never parse them as semver.
- **Release lines interleave.** `26.2-snapshot-1` (Apr 7) came out before `26.1.2` (Apr 9).

**Sorting:** use `releaseTime` descending. The manifest already comes in exactly that order (VERIFIED). To group a snapshot under its release, use the ID prefix, not the date.

### 1.3 April Fools versions

They have `type: "snapshot"` and no marker. Complete list in the manifest (VERIFIED for presence and dates; that 15w14a was a joke release is UNVERIFIED background knowledge):

| ID | `releaseTime` (UTC) |
| --- | --- |
| `15w14a` | 2015-04-01 |
| `1.RV-Pre1` | 2016-**03-31** |
| `3D Shareware v1.34` | 2019-04-01 |
| `20w14infinite` | 2020-04-01 |
| `22w13oneblockatatime` | 2022-04-01 |
| `23w13a_or_b` | 2023-04-01 |
| `24w14potato` | 2024-04-01 |
| `25w14craftmine` | 2025-04-01 |
| **`26w14a`** | 2026-04-01 |

**Trap:** `26w14a` ("Herdcraft") looks like an ordinary old-style weekly snapshot. A name-only regex misses it.

Detection rule that matches all nine and nothing else in today's data (VERIFIED against all 936 versions):

```text
is_april_fools(v) = v.type == "snapshot" && (
      v.releaseTime is April 1 (UTC)
   || v.id == "1.RV-Pre1"
)
```

The `type` check matters: `26.1.1` is a real **release** published on 2026-04-01. As a second signal, any `YYwWWx` ID with `YY >= 26` is a joke version. The 2013 "2.0" joke is not in the manifest.

### 1.4 Version JSON

Real 26.4.1 document, trimmed (VERIFIED):

```json
{
  "id": "26.4.1",
  "type": "release",
  "mainClass": "net.minecraft.client.main.Main",
  "minimumLauncherVersion": 21,
  "complianceLevel": 1,
  "assets": "36",
  "assetIndex": {
    "id": "36", "sha1": "0ce67b61…", "size": 626816, "totalSize": 485393412,
    "url": "https://piston-meta.mojang.com/v1/packages/0ce67b61…/36.json"
  },
  "javaVersion": { "component": "java-runtime-epsilon", "majorVersion": 25 },
  "downloads": {
    "client": { "sha1": "c51ee711…", "size": 42629497, "url": "https://piston-data.mojang.com/v1/objects/c51ee711…/client.jar" },
    "server": { "sha1": "20079a47…", "size": 64187408, "url": "https://piston-data.mojang.com/v1/objects/20079a47…/server.jar" }
  },
  "logging": { "client": {
    "argument": "-Dlog4j.configurationFile=${path}",
    "file": { "id": "client-1.21.2.xml", "sha1": "39384bd1…", "size": 1073, "url": "https://piston-data.mojang.com/v1/objects/39384bd1…/client-1.21.2.xml" },
    "type": "log4j2-xml"
  } },
  "arguments": { "default-user-jvm": [], "game": [], "jvm": [] },
  "libraries": []
}
```

#### Fields that are missing or different by era (VERIFIED over all 936 files)

| Versions | Difference |
| --- | --- |
| rd-132211 to 17w43a (exclusive) | `minecraftArguments` (one string) instead of `arguments` |
| **13w24a to 13w38c** (all of 1.6.x) | **No `javaVersion` and no `complianceLevel`**. Default to `jre-legacy` / 8. |
| Before 13w39a, and 14w27a | No `logging` |
| 1.14.4 to 1.21.11 | `downloads` also has `client_mappings` / `server_mappings` (not 19w34a to 19w35a) |
| 26.1-snapshot-1 onward | Mappings are gone: the client is not obfuscated any more |
| 26.1-snapshot-2 onward | New `arguments["default-user-jvm"]` |

#### `arguments["default-user-jvm"]` (new in 2026)

These are the *default user* JVM arguments: what the official launcher pre-fills and the user may replace. Exact value for 26.4.1, VERIFIED:

```json
[
  { "value": ["-XX:ErgoHeapSizeLimit=4G", "-XX:MaxRAMPercentage=25", "-XX:+UseCompactObjectHeaders",
              "-XX:+AlwaysPreTouch", "-XX:+UseStringDeduplication"] },
  { "rules": [ { "action": "allow", "os": { "name": "osx" } },
               { "action": "allow", "os": { "name": "linux" } },
               { "action": "allow", "os": { "name": "windows", "versionRange": { "min": "10.0.17134" } } } ],
    "value": ["-XX:+UseZGC"] },
  { "rules": [ { "action": "allow", "os": { "name": "windows", "versionRange": { "max": "10.0.17134" } } } ],
    "value": ["-XX:+UnlockExperimentalVMOptions", "-XX:+UseG1GC", "-XX:G1NewSizePercent=20",
              "-XX:G1ReservePercent=20", "-XX:MaxGCPauseMillis=50", "-XX:G1HeapRegionSize=32M"] }
]
```

- Entries may have **no `rules`** key. Treat that as "always". VERIFIED
- **`os.versionRange` is new** (`min` / `max`, dotted version). A parser that ignores it selects both groups on Windows, and Java then refuses to start: `Multiple garbage collectors selected`. VERIFIED by running Java 25 with both flags.
- Both ranges name `10.0.17134`. Treat `min` as inclusive and `max` as exclusive. UNVERIFIED which one Mojang intends.
- Earlier values: `-Xms4G -Xmx4G` (26.1-snapshot-2), `-Xms2G -Xmx4G` (26.1-snapshot-8), the percentage form (26.4-snapshot-6). VERIFIED
- An explicit `-Xmx` overrides `ErgoHeapSizeLimit` and `MaxRAMPercentage`. VERIFIED: `-Xmx6G` gave a 6 GiB heap.
- `-XX:+UseCompactObjectHeaders` is rejected by Java 21, and `--sun-misc-unsafe-memory-access=allow` (in the `jvm` args from 26.1-snapshot-1 to 26.3-snapshot-4) is too. VERIFIED. Never run a 26.x version on a Java older than its `majorVersion`.

Recommendation: use this list when the user has not customised JVM arguments. If they set memory, append `-Xmx`. If they set their own GC flags, drop the whole list.

#### `arguments.jvm` for 26.4.1 (VERIFIED)

```text
-XstartOnFirstThread                       (osx)
-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump   (windows)
-Xss1M -XX:+UnlockDiagnosticVMOptions -XX:-UseBASE64Intrinsics                             (arch x86)
-XX:StackShadowPages=32
--enable-native-access=ALL-UNNAMED
--add-exports java.base/jdk.internal.misc=ALL-UNNAMED
-Djava.library.path=${natives_directory}/java
-Djna.tmpdir=${natives_directory}/jna
-Dorg.lwjgl.system.SharedLibraryExtractPath=${natives_directory}/lwjgl
-Dio.netty.native.workdir=${natives_directory}/netty
-Dminecraft.launcher.brand=${launcher_name}
-Dminecraft.launcher.version=${launcher_version}
-cp ${classpath}
```

- Since 26.2 the natives paths have **subfolders** (`/java`, `/jna`, `/lwjgl`, `/netty`). Substitute placeholders inside strings, not only when the whole string matches. Create the folders first.
- `value` is either a string or an array of strings.
- With the old `minecraftArguments` format there are no JVM args in the file. Supply `-Djava.library.path=<natives>` and `-cp <classpath>` yourself, plus the Windows heap-dump path and macOS `-Xdock` flags if wanted.

#### `arguments.game` and placeholders (VERIFIED)

`--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --clientId ${clientid} --xuid ${auth_xuid} --versionType ${version_type}`

- `--clientId` and `--xuid` were added in 21w38a. **`--userType` was removed in 25w31a.**
- Extra placeholders in older files: `${auth_session}`, `${game_assets}`, `${user_properties}` (send `{}`), `${user_type}` (`msa`).
- Loader JSONs also use `${library_directory}` and `${classpath_separator}`.

Feature flags used in `rules[].features` (the complete set in all files, VERIFIED):

| Feature | Adds | Since |
| --- | --- | --- |
| `is_demo_user` | `--demo` | 17w43a |
| `has_custom_resolution` | `--width ${resolution_width} --height ${resolution_height}` | 17w43a |
| `has_quick_plays_support` | `--quickPlayPath ${quickPlayPath}` (log file the game writes) | 23w14a |
| `is_quick_play_singleplayer` | `--quickPlaySingleplayer ${quickPlaySingleplayer}` (save folder name) | 23w14a |
| `is_quick_play_multiplayer` | `--quickPlayMultiplayer ${quickPlayMultiplayer}` (`host[:port]`) | 23w14a |
| `is_quick_play_realms` | `--quickPlayRealms ${quickPlayRealms}` | 23w14a |

Before 23w14a the way to join a server directly is `--server HOST --port PORT`. UNVERIFIED here.

Options the client accepts that are **not** in the JSON (read from the 26.4.1 `Main` class, VERIFIED): `--graphicsBackend`, `--fullscreen`, `--disableMultiplayer`, `--disableChat`, `--resourcePackDir`, `--proxyHost/Port/User/Pass`, `--offlineDeveloperMode`, `--vulkanValidation`, `--jfrProfile`, `--tracy`.

#### Rule evaluation

1. No `rules`, or an empty list: allowed.
2. Otherwise start at **disallow**, go through the rules in order, and let the last matching one decide.
3. A rule matches when every condition in it matches: `os.name` (`windows`, `linux`, `osx`), `os.version` (**regex** against the OS version), `os.versionRange`, `os.arch`, `features`.

The algorithm is the established launcher convention; the shapes are VERIFIED. All the shapes that exist: `{"name"}`, `{"name","version"}` with `^10\.5\.\d$` (osx) or `^10\.` (windows), `{"name","versionRange"}`, `{"arch":"x86"}`. The only `arch` value ever used is **`x86`**, meaning 32-bit. There is no arm64 rule anywhere.

### 1.5 Libraries and natives

| Era | Native format | Tag |
| --- | --- | --- |
| rd-132211 to 1.18.2 / 22w17a | **Old:** `natives` map + `downloads.classifiers` + `extract.exclude`. The launcher must unzip them. | VERIFIED |
| 22w18a | Both formats in the same file | VERIFIED |
| 1.19-pre1 onward | **New:** each native is its own library with a 4-part name and an OS rule. They go on the classpath and LWJGL extracts itself. | VERIFIED |

Old style (1.12.2):

```json
{ "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209",
  "natives": { "linux": "natives-linux", "osx": "natives-osx", "windows": "natives-windows" },
  "extract": { "exclude": ["META-INF/"] },
  "rules": [ { "action": "allow" }, { "action": "disallow", "os": { "name": "osx" } } ],
  "downloads": { "artifact": {}, "classifiers": { "natives-windows": { "path": "…", "sha1": "…", "size": 613748, "url": "…" } } } }
```

New style (26.4.1):

```json
{ "name": "org.lwjgl:lwjgl-sdl:3.4.3-mojang:natives-windows-arm64",
  "rules": [ { "action": "allow", "os": { "name": "windows" } } ],
  "downloads": { "artifact": { "path": "…", "sha1": "…", "size": 0, "url": "https://libraries.minecraft.net/…" } } }
```

Gotchas, all VERIFIED:

- `natives` values can contain `${arch}`: replace with `32` or `64` (`natives-windows-${arch}`, Twitch libraries in 1.7.x to 1.8.x).
- Old native libraries often have **no `downloads.artifact`**. Do not add them to the classpath.
- A `natives` map can list an OS that `classifiers` lacks. Skip instead of failing.
- The same `group:artifact` appears several times with different versions for macOS. Apply rules **before** de-duplicating.
- In the new style, `group:artifact` repeats once per classifier. De-duplicate by `group:artifact:classifier`, or natives disappear.
- `natives-macos` and `natives-macos-arm64` carry the same rule. Loading both is what the official data asks for; filtering by CPU is optional and saves downloads.
- The Mojang build suffix is real: from 26.4-pre-3 LWJGL is `3.4.3-mojang`, which exists only on `libraries.minecraft.net`, not on Maven Central.

#### CPU architecture coverage in official metadata (VERIFIED)

| Platform | Official natives | What to do for the rest |
| --- | --- | --- |
| Windows arm64 | 22w18a onward (not 1.19.3-rc1 and rc2) | Older: run x64 Java under Windows emulation (UNVERIFIED) |
| macOS arm64 | 1.19-pre1 onward | Older: run x64 Java under Rosetta 2 (UNVERIFIED), or community-patched LWJGL |
| **Linux arm64** | **Never.** Only netty has `linux-aarch_64`. | Replace LWJGL, see below |
| Windows x86 (32-bit) | 1.19-pre1 to 26.3-pre-2. **Dropped in 26.3-pre-3.** | Not supported |

Linux arm64: Maven Central has `natives-linux-arm64` for LWJGL 3.3.3 and 3.4.3 (HTTP 200, VERIFIED), but not for `3.4.3-mojang` (404 on both hosts, VERIFIED). Prism Launcher's metadata also has no linux-arm64 entry for `3.4.3-mojang` (VERIFIED). For 26.4+, the only candidate is replacing the entire LWJGL set, Java jars and natives, with stock 3.4.3. That this works with the game is UNVERIFIED. Ship Linux arm64 as "experimental".

Prism maintains override data for ARM (`https://meta.prismlauncher.org/v1/org.lwjgl3/index.json`, `…/org.lwjgl/index.json`). It points at third-party GitHub builds for LWJGL 2 and 3.2.x. Do not depend on their server; decide per source whether to trust those binaries.

#### Platform changes in 2026

| Change | Since | Source | Tag |
| --- | --- | --- | --- |
| No obfuscation, no mappings | 26.1-snapshot-1 | [article](https://www.minecraft.net/en-us/article/removing-obfuscation-in-java-edition), class names in the jar | VERIFIED |
| Vulkan backend added | 26.2-snapshot-1 | [notes](https://www.minecraft.net/en-us/article/minecraft-26-2-snapshot-1) | VERIFIED (doc) |
| GLFW replaced by **SDL3** | 26.3-snapshot-4 | [notes](https://www.minecraft.net/en-us/article/minecraft-26-3-snapshot-4), `lwjgl-sdl` in libraries | VERIFIED |
| **Vulkan is the default**, OpenGL is the fallback | 26.4 | [notes](https://www.minecraft.net/en-us/article/minecraft-java-edition-26-4) | VERIFIED (doc) |

- A launcher "use system GLFW" setting does nothing from 26.3 on.
- `--graphicsBackend opengl|vulkan|default` forces a backend per launch. The option exists in 26.2, 26.3 and 26.4.1, not in 26.1.2 (VERIFIED in the jars). Values go through jopt-simple's `EnumConverter`, so case should not matter (UNVERIFIED).
- The same setting is stored in `options.txt` under the key `preferredGraphicsBackend` (key VERIFIED in the class, exact value quoting UNVERIFIED). Prefer the launch option: it does not modify user files.

### 1.6 Assets

- Index: `assetIndex.url`. Verify its `sha1`.
- Object: `https://resources.download.minecraft.net/<first 2 hex of hash>/<hash>`. VERIFIED
- Store as `assets/objects/<2 hex>/<hash>` and `assets/indexes/<assetIndex.id>.json`.
- The index ID is shared across versions and is not a version number: `36`, `1.12`, `legacy`, `pre-1.6`, `1.9-aprilfools`. The content for an ID can change, so compare the SHA-1.
- 26.4.1 has 5,404 objects, 485 MB. Different names can share a hash: de-duplicate downloads by hash.

| Index | Flag | Used by | What the launcher does |
| --- | --- | --- | --- |
| `pre-1.6` | `"map_to_resources": true` | rd-132211 to 1.5.2 / 13w23b | Copy objects by name into `<gameDir>/resources/` |
| `legacy` | `"virtual": true` | 13w24a to 13w48b (1.6.x, 1.7.2) | Copy objects by name into `assets/virtual/legacy/` and pass that as `${game_assets}` |
| others | none | 1.7.3 (13w49a) onward | Pass `${assets_root}` and `${assets_index_name}` |

Flags and version ranges VERIFIED. The folder handling is the established convention (UNVERIFIED by launch).

### 1.7 Logging configuration (security relevant)

Files: `client-1.7.xml` (13w39a+), `client-1.12.xml` (17w15a+), `client-1.21.2.xml` (24w37a+). Download the file and append `argument` with `${path}` replaced. VERIFIED

For versions from 1.7 to 1.18 this is part of Mojang's Log4Shell mitigation ([advisory](https://www.minecraft.net/en-us/article/important-message--security-vulnerability-java-edition)). Never skip it for vanilla.

These configs make the game print **log4j XML events** to stdout instead of plain lines. The console view must parse them or use its own config. UNVERIFIED here.

Forge JSONs contain `"logging": {}` (VERIFIED). See [3.6](#36-merging-a-loader-json-with-its-parent).

### 1.8 Old versions

What Mojang's own metadata already gives you (VERIFIED):

- Everything from c0.0.11a to 1.5.2 runs through `net.minecraft.launchwrapper.Launch` (launchwrapper 1.5 or 1.6, from `libraries.minecraft.net`). It wraps the old applet, sets the game directory and the window icon. **No custom applet wrapper is needed.**
- Exceptions: the `rd-*` versions run their class directly, and 13w16a+ snapshots use `net.minecraft.client.main.Main`.
- Launchwrapper casts the system class loader to `URLClassLoader` (VERIFIED in bytecode). That fails on Java 9+, so **these versions need Java 8**.

What is broken today:

| Old service | State | Tag |
| --- | --- | --- |
| `s3.amazonaws.com/MinecraftResources/` (sounds, up to 1.5.2) | 404 | VERIFIED |
| `s3.amazonaws.com/MinecraftSkins/<name>.png` | 404 | VERIFIED |
| `skins.minecraft.net` | DNS name does not exist | VERIFIED |
| `session.minecraft.net/game/joinserver.jsp` | Answers 200 | VERIFIED (that a real join works is UNVERIFIED) |

What Pumice can do with only its own code:

1. **Sounds:** the `map_to_resources` copy above provides the files locally.
2. **Skins and capes:** a small HTTP proxy in Rust on `127.0.0.1`, enabled per instance with `-Dhttp.proxyHost=127.0.0.1 -Dhttp.proxyPort=<port>`. It answers the old skin URLs with textures looked up through `sessionserver.mojang.com`, and answers the resource listing. Old versions use plain HTTP, so no TLS interception is involved. Bind to loopback only, allow-list the known hosts, and refuse everything else. Design proposal, UNVERIFIED.
3. **Skin layout:** old clients expect 64x32 skins. The proxy must convert modern 64x64 skins. UNVERIFIED.
4. Avoid community proxies such as BetaCraft's: every request would go through a third party.

---

## 2. Java runtimes

### 2.1 Required version

From `javaVersion` in every version JSON, VERIFIED:

| Minecraft | Component | Java |
| --- | --- | --- |
| rd-132211 to 21w18a | `jre-legacy` (or missing) | 8 |
| 21w19a to 1.18-pre1 (includes 1.17.x) | `java-runtime-alpha` | 16 |
| 1.18-pre2 to 22w17a (includes 1.18.x) | `java-runtime-beta` | 17 |
| 22w18a to 24w13a / 24w14potato (1.19 to 1.20.4) | `java-runtime-gamma` | 17 |
| 23w35a to 1.20.2-pre | `java-runtime-gamma-snapshot` | 17 |
| 24w14a to 1.21.11 (includes 1.20.5+) | `java-runtime-delta` | 21 |
| **26.1-snapshot-1 onward** | **`java-runtime-epsilon`** | **25** |

Always read the JSON; use this table only when the field is missing. Java 17 can run the Java 16 versions (UNVERIFIED).

Loaders tighten the upper bound: launchwrapper-based setups (Forge up to 1.12.2, old vanilla) must use exactly Java 8.

### 2.2 Mojang runtime manifest

`GET https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json`: VERIFIED

The hash in this URL is fixed even though the content changes (builds from 2026-11-30 are in it). It is not a content hash you can verify.

```json
{ "windows-x64": { "java-runtime-epsilon": [ {
    "availability": { "group": 1741, "progress": 100 },
    "manifest": { "sha1": "d441e0e6…", "size": 152710, "url": "https://piston-meta.mojang.com/v1/packages/d441e0e6…/manifest.json" },
    "version": { "name": "25.0.5.1-1", "released": "2026-11-30T11:53:57+00:00" }
} ] } }
```

Coverage (VERIFIED; "-" is an **empty array**, not a missing key):

| Platform key | jre-legacy (8) | alpha (16) | beta (17) | gamma (17) | delta (21) | epsilon (25) |
| --- | --- | --- | --- | --- | --- | --- |
| `windows-x64` | 8u51 | 16.0.1 | 17.0.21.1 | 17.0.21.1 | 21.0.13.1 | 25.0.5.1 |
| `windows-x86` | 8u51 | 16.0.1 | 17.0.1 | 17.0.8 | - | - |
| `windows-arm64` | - | - | - | 17.0.21.1 | 21.0.13.1 | 25.0.5.1 |
| `linux` (x64) | 8u202 | 16.0.1 | 17.0.21.1 | 17.0.21.1 | 21.0.13.1 | 25.0.5.1 |
| `linux-i386` | 8u202 | - | - | - | - | - |
| `mac-os` (x64) | 8u74 | 16.0.1 | 17.0.21.1 | 17.0.21.1 | 21.0.13.1 | 25.0.5.1 |
| `mac-os-arm64` | - | - | - | 17.0.21.1 | 21.0.13.1 | 25.0.5.1 |

There is **no Linux arm64 key at all**. The `gamecore` key is empty.

Per-runtime file manifest (VERIFIED):

```json
{ "files": {
  "bin": { "type": "directory" },
  "bin/javaw.exe": { "type": "file", "executable": true, "downloads": {
      "lzma": { "sha1": "55536ff4…", "size": 21620, "url": "https://piston-data.mojang.com/v1/objects/55536ff4…/javaw.exe" },
      "raw":  { "sha1": "a2ca9a69…", "size": 50008, "url": "https://piston-data.mojang.com/v1/objects/a2ca9a69…/javaw.exe" } } },
  "legal/java.compiler/LICENSE": { "type": "link", "target": "../java.base/LICENSE" }
} }
```

- `lzma` is the old **LZMA-alone** format (header `5d 00 00 80 00`), not `.xz`. Decompressed output matches `raw.sha1`. VERIFIED
- `lzma` is optional: 215 of 411 files in the Windows build lack it. Fall back to `raw`. VERIFIED
- `link` entries are symlinks, common on Linux and macOS (205 each). Check that targets stay inside the runtime folder.
- Set the executable bit from `executable`.
- The Java binary is `bin/java`, `bin/javaw.exe`, or `jre.bundle/Contents/Home/bin/java` on macOS.
- Size for Java 25: about 106 MB raw, 81 MB compressed, about 400 files.

### 2.3 Adoptium (Eclipse Temurin)

```text
GET https://api.adoptium.net/v3/info/available_releases
GET https://api.adoptium.net/v3/assets/latest/{major}/hotspot?os={os}&architecture={arch}&image_type={jre|jdk}&vendor=eclipse
GET https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/{jre|jdk}/hotspot/normal/eclipse     (307 redirect to GitHub)
```

`os`: `windows`, `mac`, `linux`, `alpine-linux`. `architecture`: `x64`, `x32`, `aarch64`, `arm`.

```json
[ { "binary": { "os": "windows", "architecture": "x64", "image_type": "jre",
      "package": { "name": "OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip", "size": 49108427,
                   "checksum": "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
                   "link": "https://github.com/adoptium/temurin21-binaries/releases/download/…", "signature_link": "….sig" } },
    "release_name": "jdk-21.0.13.1+2", "version": { "major": 21, "openjdk_version": "21.0.13.1+2-LTS" } } ]
```

Use `package.checksum` (**SHA-256**). `installer` is an MSI/PKG: ignore it. All VERIFIED.

JRE coverage on the platforms we care about (VERIFIED):

| Java | win x64 | win x32 | win arm64 | mac x64 | mac arm64 | linux x64 | linux arm64 | alpine x64 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 8 | yes | yes | no | yes | **no** | yes | yes | yes |
| 16 | JDK only | JDK only | no | JDK only | **no** | JDK only | JDK only | JDK only |
| 17 | yes | yes | no | yes | yes | yes | yes | yes |
| 21 | yes | no | yes | yes | yes | yes | yes | yes |
| 25 | yes | no | **no** | yes | yes | yes | yes | yes |

A missing combination returns an **empty list** from `assets` and 404 from `binary`.

### 2.4 Azul Zulu (fills the gaps)

```text
GET https://api.azul.com/metadata/v1/zulu/packages/?java_version=8&os=macos&arch=arm64&archive_type=zip
    &java_package_type=jre&javafx_bundled=false&crac_supported=false&latest=true
    &release_status=ga&availability_types=CA&page_size=10
GET https://api.azul.com/metadata/v1/zulu/packages/{package_uuid}      (adds sha256_hash, size)
```

- The list has **no checksum**. Fetch the detail by `package_uuid` for `sha256_hash`. VERIFIED
- On Linux use `os=linux-glibc` (or `linux-musl`). `os=linux` mixes both. VERIFIED
- Without `crac_supported=false` the first result can be a CRaC build. VERIFIED
- `latest=true` still returns two versions (newest and previous). Take the highest `java_version`. VERIFIED
- JRE for macOS arm64: 8, 16, 17, 21, 25. Linux arm64: the same. Windows arm64: 16, 21, 25, **not 8 or 17**. VERIFIED

### 2.5 Recommended strategy

1. Look for a Java the user chose, then runtimes Pumice already manages.
2. Download **Mojang's runtime** for the exact `component`. It is what the version was tested with, is per-file verifiable, and covers win x64, win arm64 (17+), mac x64, mac arm64 (17+) and linux x64.
3. If Mojang has no build: **Adoptium**, then **Azul**.
4. **Java 8 exception:** Mojang's is 8u51 on Windows, from 2015. Prefer Temurin 8 for modded instances, because some mods and old installers need newer updates (UNVERIFIED). On macOS arm64 use Zulu 8.
5. Read the actual version with `java -XshowSettings:properties -version` and check `java.specification.version` and `os.arch` before launch.

| Need | Source |
| --- | --- |
| Java 8, macOS arm64 | Azul. The pre-1.19 LWJGL natives are x64 only, so vanilla needs x64 Java with Rosetta, or patched LWJGL. |
| Java 8, Linux arm64 | Adoptium |
| Java 25, Windows arm64 | Mojang or Azul (not Adoptium) |
| Any, Linux arm64 | Adoptium or Azul (not Mojang) |
| Any, musl Linux | Adoptium `alpine-linux` or Azul `linux-musl` |

Record provider, version and hash per runtime, and re-check for updates occasionally.

---

## 3. Mod loaders

### 3.1 Fabric

Base: `https://meta.fabricmc.net`. All VERIFIED.

| Endpoint | Returns |
| --- | --- |
| `/v2/versions/game` | `[{"version":"26.4.1","stable":true}]`, 548 entries, 1.14-era snapshots onward, April Fools included |
| `/v2/versions/loader` | `[{"version":"0.20.1","stable":true,"maven":"net.fabricmc:fabric-loader:0.20.1"}]`, newest first |
| `/v2/versions/loader/{game}` | Same loaders with `launcherMeta` and `intermediary` |
| `/v2/versions/loader/{game}/{loader}/profile/json` | Ready launcher JSON |

```json
{ "id": "fabric-loader-0.20.1-26.4.1", "inheritsFrom": "26.4.1", "type": "release",
  "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
  "arguments": { "game": [], "jvm": [ "-XX:+UnlockDiagnosticVMOptions", "-XX:-UseBASE64Intrinsics",
                                      "-DFabricMcEmu= net.minecraft.client.main.Main " ] },
  "libraries": [
    { "name": "org.ow2.asm:asm:9.10.1", "url": "https://maven.fabricmc.net/", "sha1": "ada2141c…", "sha256": "…", "size": 126151 },
    { "name": "net.fabricmc:fabric-loader:0.20.1", "url": "https://maven.fabricmc.net/" }
  ] }
```

- `-DFabricMcEmu= net.minecraft.client.main.Main ` contains **spaces**. Pass it as one argv element and never build a shell string.
- Library format here is `name` + `url` (repository root) and optional hashes, **not** `downloads.artifact`. Build the path from the Maven coordinate.
- `fabric-loader` itself has **no hash**. Get `<jar url>.sha1` from the Maven (works, VERIFIED).
- For 26.1+ the profile has **no `net.fabricmc:intermediary`** library, and `/v2/versions/loader/{game}` reports it as `0.0.0`. For 1.21.11 and older it is still there.
- An unsupported game version gives **HTTP 400** with a plain-text body or `[]`, not 404.
- `releaseTime` in the profile is a build time. Do not sort by it.

Fabric for older Minecraft: Legacy Fabric (`https://meta.legacyfabric.net/v2/versions/game`, 1.3 to 1.13.2), Ornithe (`https://meta.ornithemc.net/v3/versions/game`), Babric (`https://meta.babric.glass-launcher.net/v2/versions/game`, b1.7.3 only). Those endpoints answer (VERIFIED); their profiles were not examined.

### 3.2 Quilt

Base: `https://meta.quiltmc.org/v3`, same routes as Fabric. VERIFIED

- **Not sorted.** `/versions/loader/{game}` starts with `0.20.0-beta.9`. The global list is only nearly sorted. Sort by parsed version.
- There is **no `stable` flag** on loaders. A version without `-` is stable. Newest stable: `0.30.2`.
- **A listed loader can have no profile.** `0.30.2` is listed for 26.4.1, but its `profile/json` returned 404 on repeated calls. `0.30.0` and `0.31.0-beta.9` work. On 404, try the next older stable loader and tell the user.
- Libraries have **no hashes at all** in the profile. Use `.sha1` files from `https://maven.quiltmc.org/repository/release/` and `https://maven.fabricmc.net/`.
- Up to 1.21.11 the profile adds `org.quiltmc:hashed` and `net.fabricmc:intermediary`.
- Recent Sodium and Iris builds no longer list Quilt (Sodium's Quilt listings stop at 1.20.6, Iris's at 1.21.11). VERIFIED on Modrinth.

### 3.3 NeoForge

| Purpose | URL | Tag |
| --- | --- | --- |
| Version list | `https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge` | VERIFIED |
| Latest with prefix | `https://maven.neoforged.net/api/maven/latest/version/releases/net/neoforged/neoforge?filter=21.1.` | VERIFIED |
| 1.20.1 list | `https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/forge` | VERIFIED |
| Installer | `https://maven.neoforged.net/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar` (+ `.sha1`) | VERIFIED |
| Installer, 1.20.1 | `https://maven.neoforged.net/releases/net/neoforged/forge/{v}/forge-{v}-installer.jar` | VERIFIED |

Version to Minecraft mapping (VERIFIED against all 1,926 versions):

| NeoForge | Minecraft | Rule |
| --- | --- | --- |
| `20.2.93`, `21.1.269`, `21.11.48` | 1.20.2, 1.21.1, 1.21.11 | `A.B.build` means `1.A.B` |
| `21.0.167` | 1.21 | `B == 0`: drop it |
| **`26.4.1.7-beta`** | 26.4.1 | **Four parts:** `YY.drop.hotfix.build` |
| **`26.4.0.34-beta`** | 26.4 | hotfix `0`: drop it |
| `26.1.0.0-alpha.13+snapshot-10` | 26.1-snapshot-10 | the `+` suffix names the snapshot |
| `0.25w14craftmine.5-beta` | 25w14craftmine | leading `0.` |
| `1.20.1-47.1.106` (artifact `forge`) | 1.20.1 | after the dash |

- The `forge` artifact list also has one stray entry, `47.1.82`, with no Minecraft prefix. Skip it.
- **Do not use `<latest>` from `maven-metadata.xml`.** It says `21.1.269` because that was published last. The API's `latest` with a `filter` is correct.
- `filter` is a plain prefix: `filter=21.1` returns `21.11.48`, and `filter=21.1.` returns `21.1.269` (both VERIFIED). End it with a dot.
- `-beta` means not recommended yet. 26.4 and 26.4.1 have only betas today; 26.3 has stable builds.
- Safest: read `minecraft` from the installer's `install_profile.json` after download and compare.

### 3.4 Forge

| Purpose | URL | Tag |
| --- | --- | --- |
| Builds per Minecraft version | `https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json` | VERIFIED |
| Recommended and latest | `https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json` | VERIFIED |
| Files of a build, with **MD5** | `https://files.minecraftforge.net/net/minecraftforge/forge/{full}/meta.json` | VERIFIED |
| Files | `https://maven.minecraftforge.net/net/minecraftforge/forge/{full}/forge-{full}-installer.jar` (+ `.sha1`) | VERIFIED |

```json
{ "homepage": "https://files.minecraftforge.net/net/minecraftforge/forge/",
  "promos": { "26.3-recommended": "66.1.13", "26.4-latest": "67.0.8", "26.4.1-latest": "68.0.2" } }
```

- `{full}` is `<mc>-<forge>`, for example `26.4.1-68.0.2`. **Some builds from 1.7.2 to 1.11.x have a branch suffix**: `1.7.10-10.13.4.1614-1.7.10`. Promotions omit it. Look up the full string in `maven-metadata.json`.
- `maven-metadata.json` lists oldest first within each version.
- Forge has a new major per Minecraft version, hotfixes included: 26.4 is 67, 26.4.1 is 68.
- 1.7.10-pre4 is written `1.7.10_pre4`.

**Forge asks not to be automated.** Installers from 1.12.2 to 26.4.1 contain this comment (VERIFIED in every one opened except the legacy ones):

> Please do not automate the download and installation of Forge. Our efforts are supported by ads from the download page. If you MUST automate this, please consider supporting the project through https://www.patreon.com/LexManos/

This is a request, not a licence term (the installer is LGPL-2.1). Other launchers automate it. The project owner should decide. Suggested: automate it, show a visible "Support Forge" link in the Forge install screen, download only from their Maven, and never mirror.

### 3.5 Forge and NeoForge installer formats

| Format | How to recognise it | Versions |
| --- | --- | --- |
| **New** | `install_profile.json` has `spec` (0 or 1) and `json` | NeoForge all; Forge 1.13+ and late 1.12.2 (2860 yes, 2847 no) |
| **Legacy** | `install_profile.json` has `install` and `versionInfo` | Forge 1.5.2 to 1.12.2 |
| **None** | no installer in `meta.json`, only `universal` or `client` zip | Forge 1.1 to 1.5.1 |

VERIFIED by opening installers for 26.4.1, 1.20.1, 1.16.5, 1.13.2, 1.12.2 (two), 1.7.10, 1.6.4, 1.5.2 and NeoForge 26.4.1, 21.1, 1.20.1. Detect by content, not by version.

#### New format

`install_profile.json`, NeoForge 26.4.1.7-beta (trimmed, VERIFIED):

```json
{ "spec": 1, "profile": "NeoForge", "version": "neoforge-26.4.1.7-beta", "minecraft": "26.4.1", "json": "/version.json",
  "data": {
    "BINPATCH":    { "client": "/data/client.lzma", "server": "/data/client.lzma" },
    "PATCHED":     { "client": "[net.neoforged:minecraft-client-patched:26.4.1.7-beta]", "server": "[…]" },
    "MCP_VERSION": { "client": "'26.4.1-1'", "server": "'26.4.1-1'" } },
  "processors": [
    { "sides": ["server"], "jar": "…", "classpath": ["…"], "args": ["…"] },
    { "jar": "net.neoforged.installertools:installertools:4.0.17:fatjar",
      "classpath": ["net.neoforged.installertools:installertools:4.0.17:fatjar"],
      "args": ["--task", "PROCESS_MINECRAFT_JAR", "--no-mod-manifest", "--input", "{MINECRAFT_JAR}", "--output", "{PATCHED}",
               "--extract-libraries-to", "{ROOT}/libraries/", "--apply-patches", "{BINPATCH}"] } ],
  "libraries": [ { "name": "…", "downloads": { "artifact": { "path": "…", "url": "…", "sha1": "…", "size": 0 } } } ] }
```

#### Algorithm (client side)

Written from the installer source ([Forge](https://github.com/MinecraftForge/Installer), [NeoForge](https://github.com/neoforged/LegacyInstaller)) and **run as a prototype**. It worked for NeoForge 26.4.1.7-beta and 21.1.269, and Forge 26.4.1-68.0.2, 1.20.1-47.4.32, 1.16.5-36.2.42 and 1.12.2-14.23.5.2860. Every declared hash matched, and the NeoForge 26.4.1 result was byte-identical to the official installer's. VERIFIED

1. **Download** the installer. Check it against `<url>.sha1`.
2. **Read** `install_profile.json` and the file named by `json` (`/version.json`, strip the leading slash).
3. **Get libraries** from *both* files:
   - `url` present: download, check `sha1`.
   - `url` is `""`: look inside the installer at `maven/<path>` and check `sha1`.
   - `url` is `""` and not in the installer: **a processor will create it** (`forge:26.4.1-68.0.2:client`). Not an error at this point.
4. **Get the vanilla client jar** for `minecraft`.
5. **Resolve `data`** for the side `client`:
   - `[group:artifact:version(:classifier)(@ext)]`: absolute path in the libraries folder
   - `'text'`: literal, remove the quotes
   - anything else: a file in the installer. Extract to a temporary folder and use that path.
6. **Add built-in values:** `SIDE` (`client`), `MINECRAFT_JAR`, `MINECRAFT_VERSION`, `ROOT` (install root), `INSTALLER` (installer path), `LIBRARY_DIR`.
7. **For each processor**, in order:
   1. Skip it if `sides` exists and does not contain `client`.
   2. Resolve `outputs` (keys and values). If it is non-empty and every file exists with the expected SHA-1, skip: cached. Delete files that do not match.
   3. Find `Main-Class` in the manifest of `jar`. Unfold continuation lines (72-byte wrapping).
   4. Class path: `jar` first, then every `classpath` entry.
   5. Resolve `args`: `[coord]` becomes a path; otherwise replace tokens.
   6. Run `java -cp <classpath> <Main-Class> <args…>` as a child process. Non-zero exit is a failure.
   7. Check every `outputs` SHA-1.
8. **Save** `version.json` as the loader profile. Delete the temporary folder.

**Token replacement** scans left to right: `{KEY}` inserts the value (unknown key is an error), `'text'` inserts the text without quotes, `\x` inserts `x`. Tokens can be inside a longer string: `{ROOT}/libraries/`.

**Maven path:** `group.with.dots:artifact:version[:classifier][@ext]` becomes `group/with/dots/artifact/version/artifact-version[-classifier].ext`, default `jar`.

Notes:

- `outputs` is often missing (all of NeoForge, last steps of Forge 1.20.1). Then nothing verifies the result. For Forge compare with `PATCHED_SHA` when it is in `data`. Always write a completion marker **after** success, and redo everything if it is missing.
- Processors download too: `DOWNLOAD_MOJMAPS` fetches mappings from Mojang (1.17 to 1.21.11). Installing offline fails there unless pre-seeded.
- Java: Java 8 worked for 1.16.5, 17 for 1.20.1, 21 for 21.1, 25 for 26.x. Use the version the game itself needs.
- Time on a desktop PC: 3 s (NeoForge 26.4.1), 13 s (Forge 26.4.1), 28 s (1.20.1, 21.1), plus downloads.
- Processors run arbitrary code from the installer. Only accept installers from the official Mavens with a matching SHA-1.

#### Alternative: run the installer headless

| Installer | Client option | Tag |
| --- | --- | --- |
| NeoForge | `--install-client [dir]` or `--installClient [dir]` | VERIFIED, ran |
| Forge, new format | `--installClient [dir]` | VERIFIED, ran (26.4.1); listed in `--help` for 1.20.1, 1.16.5, 1.12.2-2860 |
| Forge, legacy format | **none**, only `--installServer` and `--extract` | VERIFIED |

- Needs a `launcher_profiles.json` in the folder. With `{"profiles":{}}` it works; without it NeoForge exits 1: "There is no minecraft launcher profile…". VERIFIED
- It writes `versions/`, `libraries/` and a profile entry, and it downloads the vanilla jar again.
- With no directory, NeoForge defaults to the user's real `.minecraft`. **Always pass the directory.**
- Exit code 0 or 1. Output is text for people.
- `java.awt.headless` is not needed for these options (UNVERIFIED on a Linux machine without a display).

**Recommendation:** implement the processor algorithm. It is about 150 lines, shares Pumice's download pool and cache, gives real progress and cancellation, and also covers Forge versions whose installers lack the option. Keep the headless installer as a fallback behind a "retry with the official installer" action.

#### Legacy format (Forge 1.5.2 to 1.12.2)

```json
{ "install": { "path": "net.minecraftforge:forge:1.12.2-14.23.5.2847", "filePath": "forge-1.12.2-14.23.5.2847-universal.jar",
               "target": "1.12.2-forge1.12.2-14.23.5.2847", "minecraft": "1.12.2" },
  "versionInfo": { "id": "…", "inheritsFrom": "1.12.2", "mainClass": "net.minecraft.launchwrapper.Launch", "minecraftArguments": "…",
    "libraries": [ { "name": "net.minecraftforge:forge:1.12.2-14.23.5.2847", "url": "https://maven.minecraftforge.net/" },
                   { "name": "org.ow2.asm:asm-all:5.2", "url": "https://maven.minecraftforge.net/",
                     "checksums": ["2ea49e08b876bbd33e0a7ce75c8f371d29e1f10a"], "serverreq": true, "clientreq": true } ] } }
```

1. Extract `install.filePath` from the installer to the library path of `install.path`.
2. Use `versionInfo` as the profile. No processors.
3. Libraries: no `url` means `https://libraries.minecraft.net/`. Skip entries with `"clientreq": false`. `checksums` is a list and any match is fine.
4. 1.6.4 and older have **no `inheritsFrom`**. Take the parent from `install.minecraft`.
5. `install.stripMeta: true` (1.5.2) tells the installer to remove signatures from the vanilla jar. UNVERIFIED in detail.
6. Some old URLs return a `.pack.xz` only. UNVERIFIED; test each library.

VERIFIED for the shapes. Needs Java 8.

#### Before 1.5.2: jar mods

- `meta.json` lists `client` (1.1 to early 1.3.2 builds, e.g. 4.0.0.172) or `universal` (later 1.3.2 builds, e.g. 4.3.5.318, to 1.5.1) as a **zip**. VERIFIED
- Build a patched jar at launch: vanilla `client.jar` minus `META-INF/`, then the zip's entries on top. Keep it private to the instance and never distribute it.
- FML 1.3.2 to 1.5.2 downloads libraries at first start from a URL that is now dead (`files.minecraftforge.net/fmllibs/…` gives 404, VERIFIED). Pre-seed `<gameDir>/lib/`:

| Minecraft | Files |
| --- | --- |
| 1.3.2 | `argo-2.25.jar`, `guava-12.0.1.jar`, `asm-all-4.0.jar` |
| 1.4 to 1.4.7 | those plus `bcprov-jdk15on-147.jar` |
| 1.5 to 1.5.2 | `argo-small-3.2.jar`, `guava-14.0-rc3.jar`, `asm-all-4.1.jar`, `bcprov-jdk15on-148.jar`, `scala-library.jar`, and a deobfuscation-data zip |

Names and SHA-1s are in Prism's [VersionFilterData.cpp](https://github.com/PrismLauncher/PrismLauncher/blob/develop/launcher/minecraft/VersionFilterData.cpp). Most are normal Maven artifacts, some are in Forge's Maven under other names. Prism's mirror `https://files.prismlauncher.org/fmllibs/` works (VERIFIED), but it is theirs: ask before using it.

**Recommendation:** ship new and legacy formats first. Offer 1.5.2 as the oldest supported Forge. Treat jar mods as a later feature.

### 3.6 Merging a loader JSON with its parent

1. Start from the parent (`inheritsFrom`).
2. Scalars (`mainClass`, `id`, `minecraftArguments`): the child wins.
3. `arguments.game` and `arguments.jvm`: parent, then child. Keep `default-user-jvm` from the parent.
4. `libraries`: child first, then parent. On the same `group:artifact[:classifier]` keep **the child's**. Two ASM versions on the classpath stop Fabric from starting (UNVERIFIED here, well known).
5. `javaVersion`, `assetIndex`, `downloads`: from the parent.
6. `logging: {}` in Forge: the child replaces the parent's config with nothing, because Forge ships its own log4j setup. VERIFIED that it is there on purpose in the Forge build script; the intent is UNVERIFIED. For Forge 1.12.2 and older this drops Mojang's Log4Shell config, so warn about or avoid builds older than the fixed ones.

**The `${version_name}` trap** (Forge 1.17 to 1.20.x, NeoForge up to 21.x). Those JSONs pass:

```text
-DignoreList=client-extra,${version_name}.jar
```

BootstrapLauncher skips classpath entries whose **file name starts with** one of these (VERIFIED in its source). The official launcher copies the vanilla jar to `versions/<loader id>/<loader id>.jar`, so the name matches. If Pumice keeps the vanilla jar as `1.21.1.jar` and sets `version_name` to `neoforge-21.1.269`, it is not skipped, and the game fails with a duplicate-module error (consequence UNVERIFIED). Fix: when replacing the placeholder **inside `-DignoreList`**, use the real file stem of the client jar.

NeoForge 26.x: the patched client (`net.neoforged:minecraft-client-patched`) is **not in `version.json`** (VERIFIED). NeoForge finds it through `-DlibraryDirectory`. Do not delete it as an orphan file. Forge 26.x lists its patched jar.

### 3.7 LiteLoader

Dead. `https://dl.liteloader.com/versions/versions.json` returns HTTP 500 (VERIFIED). Last Minecraft version 1.12.2 (UNVERIFIED). Modrinth still has a `liteloader` loader tag (VERIFIED), and Prism still has metadata for it. **Skip.** Let users add the jar by hand to a 1.12.2 Forge instance.

---

## 4. OptiFine and shader mods

### 4.1 OptiFine

Terms ([optifine.net/copyright](https://optifine.net/copyright)), VERIFIED:

> It may not be placed on any web site or otherwise distributed publicly without advance written permission.

Personal, private use of the unmodified file is allowed.

Current builds ([downloads](https://optifine.net/downloads), VERIFIED): **26.3 HD U K3** (release, 2026-12-10), 26.2 K2 pre5 and 26.1.2 K1 pre2 (previews), 1.21.11 J9. **None for 26.4.** The 26.3 build lists NeoForge support.

| Action | Allowed? |
| --- | --- |
| Bundle or mirror the jar | No |
| Use someone else's mirror (BMCLAPI, as HMCL does) | No: that is redistribution we would depend on |
| Scrape the download page to skip the ad page | Avoid. The author earns from it. Nothing in the terms allows it. |
| Open the download page in the browser, then accept the file by drag and drop or a watched folder | **Yes, do this** |
| Run the user's jar on the user's computer to patch their own client | Yes: private use |

How to install a user-supplied jar:

- **On Forge (up to 1.21.11) or NeoForge (26.3):** put it in `mods/`. That is all.
- **Standalone:** HMCL's code ([OptiFineInstallTask.java](https://github.com/HMCL-dev/HMCL/blob/main/HMCLCore/src/main/java/org/jackhuang/hmcl/download/optifine/OptiFineInstallTask.java)) shows the steps. Read from source, not run (UNVERIFIED):
  1. If the jar has `optifine/Patcher.class`: `java -cp OptiFine.jar optifine.Patcher <client.jar> <OptiFine.jar> <output.jar>`. Else use the jar itself.
  2. Extract the launchwrapper inside it (`launchwrapper-2.0.jar`, or `launchwrapper-of-<v>.jar` with the version in `launchwrapper-of.txt`). Else use `net.minecraft:launchwrapper:1.12`.
  3. Main class `net.minecraft.launchwrapper.Launch`, plus `--tweakClass optifine.OptiFineTweaker`.
- **On Fabric:** OptiFabric is abandoned (last commit January 2024, VERIFIED), is not on Modrinth, and Iris declares it as incompatible. **Do not offer it.**

Detect it by `optifine/` or `net/optifine/` classes, or the name `OptiFine_*.jar` / `preview_OptiFine_*.jar`. **Default to suggesting Sodium + Iris.**

### 4.2 Sodium, Iris, Oculus

Modrinth, all VERIFIED:

| Mod | Project ID | Mod ID | Loaders and newest | Needs |
| --- | --- | --- | --- | --- |
| Sodium | `AANobbMI` | `sodium` | Fabric, NeoForge: 26.4.1 | - |
| Iris | `YL57xq9U` | `iris` | Fabric, NeoForge: 26.4.1 | Sodium (required dependency with a pinned version ID) |
| Oculus | `GchcoXML` | `oculus` | Forge 1.16.5 to 1.20.1, NeoForge 1.20.1. Last release 2024-12-24. | Embeddium (or Rubidium on older) |
| Embeddium | `sk9rgfiA` | `embeddium` | Forge 1.16.5 to 1.20.2, NeoForge 1.20.1 to 1.21.4. Last release 2025-01-24. | - |

- **Forge 1.21+ and 26.x have no Iris, Sodium or Oculus.** Recommend NeoForge or Fabric to people who want shaders.
- Sodium's licence is Polyform Shield, not open source. Downloading it from Modrinth is fine; bundling it is not.
- When resolving Iris, use the `version_id` in its dependency, not "newest Sodium".
- The URL needs percent-encoding: `loaders=%5B%22fabric%22%5D`. Raw quotes return a non-JSON error.

### 4.3 Shader packs

- Files go in `<gameDir>/shaderpacks/` as a `.zip` or a folder, which contains `shaders/`.
- Modrinth: `project_type: "shader"`, with loaders `iris`, `optifine`, `canvas`, `vanilla`. VERIFIED. `vanilla` packs are core-shader **resource packs** and go in `resourcepacks/`.
- The active pack is in `config/iris.properties` (Iris, Oculus) or `optionsshaders.txt` (OptiFine). UNVERIFIED.
- Before installing a pack, check that the instance has an **enabled** mod with ID `iris` or `oculus`, or OptiFine. If not, offer to install Iris.

Where to read mod IDs: `fabric.mod.json`, `quilt.mod.json`, `META-INF/neoforge.mods.toml` (NeoForge 1.20.5+), `META-INF/mods.toml` (Forge, NeoForge 1.20.1), `mcmod.info` (1.12.2 and older).

### 4.4 Shaders and Vulkan

Vulkan is the default since 26.4. Many articles say Iris works only with OpenGL. **That is out of date.** Iris 1.12.3+26.3 (2026-12-05) says: "This is a large rewrite of Iris, adding support for running shaders on top of Vulkan." ([Modrinth versions](https://modrinth.com/mod/iris/versions), and the 1.12.5 jar contains Vulkan mixins). VERIFIED

| Minecraft | Iris | Advice |
| --- | --- | --- |
| 26.4+ | 1.12.3+ | Nothing to do. Offer OpenGL as a troubleshooting switch. |
| 26.3 | 1.12.3+ | As above |
| 26.2, 26.3 | 1.11.x or older | OpenGL only: use `--graphicsBackend opengl` |
| 26.1 and older | any | No Vulkan |

---

## 5. Horizon

[horizon-rust/horizon](https://github.com/horizon-rust/horizon), an unofficial Rust rewrite of the Java Edition client and server. `ludovic111/horizon` redirects there. **The wiki no longer exists** (it redirects to the repository). The documentation is in `docs/` and at `playhorizon.dev`. VERIFIED

### 5.1 State

| Item | Value | Tag |
| --- | --- | --- |
| Target | Minecraft **26.4.1**, not 26.3 any more | VERIFIED |
| Licence | LGPL-3.0-or-later; older code is also MIT | VERIFIED |
| Activity | Created 2026-10-03, 16k stars, several launcher releases per day | VERIFIED |
| Quality claim | 0 of 833 known player-visible gaps open | VERIFIED (doc), their own audit |
| Platforms | Windows x64 and arm64, macOS 12+ x64 and arm64, Linux x64 (glibc; separate musl build) | VERIFIED (doc) |
| Minecraft files | None included. It needs the owner's client jar, libraries, assets **and server jar**, and Java 25 to prepare them. | VERIFIED |

### 5.2 It has an API for launchers like ours

Horizon documents a **Launch API** for third-party launchers: [launch.md](https://github.com/horizon-rust/horizon/blob/main/docs/api/launch.md), [launch-guide.md](https://github.com/horizon-rust/horizon/blob/main/docs/api/launch-guide.md), [launch-reference.md](https://github.com/horizon-rust/horizon/blob/main/docs/api/launch-reference.md). Version 0.1.1, "experimental".

The two `--launch-api` calls, the checksum and the signature were run against the real Windows x64 build. VERIFIED. Preparing and playing were not run.

**Builds:** GitHub releases with the tag `nightly` (and `nightly-<date>`, deleted after seven days). There is no stable channel.

| Platform | Asset |
| --- | --- |
| Windows | `horizon-windows-x64.zip`, `horizon-windows-arm64.zip` |
| Linux | `horizon-linux-x86_64.tar.gz` |
| macOS | `horizon-macos-arm64.zip`, `horizon-macos-x64.zip` |

- `releases/latest` is the **launcher** (`launcher@0.2.139`), not the game. Use `https://github.com/horizon-rust/horizon/releases/download/nightly/<asset>`.
- About 104 MB to download, 288 MB unpacked.

**Verification:** `SHA256SUMS` lists the hashes. `SHA256SUMS.sig` has one base64 Ed25519 signature per line, over the bytes `horizon release nightly\n` followed by the contents of `SHA256SUMS`. Public keys: [release-keys.txt](https://github.com/horizon-rust/horizon/blob/main/crates/horizon-release-sign/release-keys.txt). Verified with OpenSSL against the first key. Ship the keys inside Pumice.

**Steps:**

```sh
horizon-client  --launch-api      # JSON: launch_api, minecraft, options[], content{}, exit_codes[]
horizon-prepare --launch-api      # JSON: minecraft, java_major, schema, output_version, options[]

horizon-prepare --prepare --version-json V.json --client-jar client.jar --libraries-dir libraries --assets-dir assets \
    --server-jar server.jar --java-home JAVA25 --output PREPARED --complete --progress json

horizon-prepare --check --output PREPARED        # before every start, exit 0 = ready

horizon-client --resources PREPARED --game-dir INSTANCE --home INSTANCE --width 1280 --height 720 --session-stdin
```

- The session goes to stdin as JSON, then close stdin: `{"name":"…","uuid":"…","access_token":"…","user_type":"msa","xuid":"…"}`. Never on the command line.
- An unknown option gives exit code 2. Pass only what `options` lists.
- `--quickPlaySingleplayer WORLD` and `--quickPlayMultiplayer HOST[:PORT]` work as in vanilla.
- Progress is one JSON object per line: `message`, `fraction` (0 to 1), `error`.
- Exit codes: 0 quit, 1 error, 2 refused options, 101 panic. After 1 or 101 the last stderr line is `Horizon: crash report saved to <path>`.
- One `PREPARED` folder serves all instances of the same build. Their benchmark on Linux is 45 to 120 s; the guide says "minutes".

**Conditions they set** (VERIFIED, doc): only for a player signed in with a Microsoft account that owns Java Edition, and Mojang files are downloaded only for that owner.

### 5.3 Mods

- `.hmod` files in `horizon-mods/`: content mods and sandboxed WebAssembly mods.
- **Native mods** (`horizon-native-mods/`) are Rust source compiled on the player's computer against the exact game build, with full system access. Their launcher builds them, also from its command line (5.6).
- **Fabric, Forge and NeoForge jars do not work.** Resource packs, data packs and vanilla worlds do.
- Mods are off until enabled with `mod.<id>:true` in `horizon-mods.txt`.
- It has its own shader format. Iris packs go through a separate loader.

### 5.4 Local folders (names listed only, no files opened)

- `%APPDATA%\horizon`: default game home. Like `.minecraft`: `saves/`, `options.txt`, `servers.dat`, `logs/`, `horizon-mods/`, `horizon-native-mods/`, `config/`, plus `.horizon-cache/`.
- `%APPDATA%\horizon-launcher`: `versions/nightly-<date>-<commit>/`, `minecraft/` (own copy of assets, libraries, versions), `server-jars/`, `instances.json`, `settings.json`, `accounts.json` and `account-session.lock` (**never read these two**).

### 5.5 How Pumice supports it

As a separate kind of instance (`game: horizon`), shown as **Rust Edition**, "by Horizon, unofficial". The code is in `crates/pumice-game/src/horizon/` and can be removed without touching anything else.

- The Launch API starts the game and prepares the files. The Minecraft version comes from the build.
- An instance follows the newest build, or stays on one. The one before is kept. An update that would break a mod that works today is not taken.
- Worlds saved by the Java Edition (no `LastSavedCommit` in `level.dat`) are backed up before the first start with them.
- Java mods are refused with an explanation. Porting them is possible with the project's tools, but the result depends on the mod, so it is not offered.

### 5.6 Lists, catalogue and command line

VERIFIED on Windows x64 with the build of 2026-12-25, unless noted.

- **Signed lists**: `https://dl.playhorizon.dev/dist/{roles-N,releases,registry}.json`. An envelope `{payload, signatures[]}` with an Ed25519 signature over `horizon dist v2 <kind>\n` and the payload. The root key signs the roles, the roles sign the lists. `releases.json` names every build with the checksum of each file. Builds older than about a week are listed without files.
- **Catalogue**: `registry.json` pins one index by checksum (6.6 MB, 587 projects: 433 native mods, 116 other mods, 27 shaders, 6 resource packs, 4 modpacks). A native mod names the exact build it was made for, so many need a new version after an update of the game.
- **Their launcher as a tool**: `horizon-launcher` (LGPL-3.0, 31 MB) has a command line for installing builds, installing mods with checks, and `native-build`. With `HORIZON_LAUNCHER_HOME`, `HORIZON_HOME`, `HORIZON_LAUNCHER_LOCATION_FILE` and `HORIZON_LAUNCHER_NO_SELF_UPDATE=1` it uses only the folders it is given and needs no sign-in for this.
- **Native build**: three mods took 298 s the first time, with the download of Rust 1.99.1 (1.7 GB on disk) and the mod tools (98 MB).
- **Prepared files inside the tool's `versions` folder** are refused by the game ("isn't registered in run-leases", exit code 78) unless the tool put them there. Pumice keeps them outside and leaves a link for `native-build`.
- **It reports "somebody is playing"** to a server by default. `HORIZON_TELEMETRY_URL=off` and `HORIZON_NO_HEARTBEAT=1` stop that; Pumice always sets both.
- The log has the format of the Java Edition. Loading is over at `Horizon: resources loaded in`.

Risks: the API can change without notice, there is no stable channel, and legal pressure could remove the project. Keep the code isolated so it can be removed.

---

## 6. Bedrock Edition

### 6.1 Facts

| Platform | State | Tag |
| --- | --- | --- |
| Windows | Moved from UWP to **GDK** with 1.21.120. Installed by the Microsoft Store or the Xbox app. | VERIFIED ([Microsoft](https://learn.microsoft.com/en-us/minecraft/creator/documents/gdkpcprojectfolder)) |
| Windows data | `%APPDATA%\Minecraft Bedrock\` (Preview: `Minecraft Bedrock Preview`). Before: `%LOCALAPPDATA%\Packages\Microsoft.MinecraftUWP_8wekyb3d8bbwe\LocalState\` | VERIFIED (doc) |
| Windows package | Name still `Microsoft.MinecraftUWP`, family `Microsoft.MinecraftUWP_8wekyb3d8bbwe`, version scheme `1.26.7101.0` | VERIFIED on a PC with the current game |
| Protocol | `minecraft:` is registered in `HKEY_CLASSES_ROOT\minecraft` | VERIFIED |
| Store ID | `9NBLGGH2JHXJ` | VERIFIED (secondary source) |
| Linux, macOS | No official version. `mcpelauncher` (GPL-3.0) runs the **Android** APK and needs a Google Play purchase. Actively maintained: v1.8.9 (2026-12-23) adds Android build 26.71, about the current game version. Its README table (up to 1.21.73) is outdated. ([Flathub data](https://flathub.org/api/v2/appstream/io.mrarm.mcpelauncher)) | VERIFIED (doc) |

### 6.2 Why not a full Bedrock launcher

- **Entitlement** is checked by the Store and Gaming Services. There is no public API to download or license it from a third-party app.
- **Packages:** version switchers get packages from Windows Update or Store endpoints that are not a public API, and register them in developer mode. GDK packages are encrypted. Working around that would mean circumventing protection. (UNVERIFIED technical detail, but the conclusion does not depend on it.)
- **EULA:** "we need all game downloads and updates to come from a source that we authorize." VERIFIED
- **mcpelauncher** needs a Google login and a separate Play Store purchase, has known Xbox sign-in problems, and warns that the newest game update may not work. Its v1.8.5 notes also expect future versions to need a Microsoft Store licence. It is a separate GPL-3.0 application that users can install themselves.
- Nothing of Pumice's core (Java, loaders, mods, instances) applies to it.

### 6.3 Recommendation

**Version 1: skip it.** If users ask, add one Windows-only tile that detects the official game and opens it:

- Detect: `PackageManager.FindPackagesForUser` with the family name above. Do not use the registry protocol key alone: it can stay behind after an uninstall.
- Launch: open `minecraft://`, or activate the app through the package's AppUserModelId. Opening `minecraft://` was not tested (UNVERIFIED).
- Not installed: open `ms-windows-store://pdp/?productid=9NBLGGH2JHXJ`.
- Do not download, patch, switch versions, or read account data. Show nothing on Linux and macOS.

---

## 7. Rules that bind the launcher

From the [EULA](https://www.minecraft.net/en-us/eula) and [Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines), VERIFIED:

- Tools are allowed "as long as they do not seem official or approved by us, such as by using our logos."
- Do not redistribute the game, its files or modified versions. Patched client jars stay on the user's computer. **Instance export must never include client jars, patched jars, libraries or assets.**
- All downloads come from Mojang's hosts. No mirrors.
- "Minecraft" can be in a secondary title or description, not the main name. "Pumice - a launcher for Minecraft: Java Edition" is fine.
- Show this prominently in the app, README, website and store pages: **"NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT."**
- State who publishes it and how to contact them. The guidelines say that chat and forum links alone are not acceptable contact methods.

---

## 8. Implementation checklist

**Networking**

- Hosts: `piston-meta.mojang.com`, `piston-data.mojang.com`, `launchermeta.mojang.com`, `launcher.mojang.com`, `libraries.minecraft.net`, `resources.download.minecraft.net`, `meta.fabricmc.net`, `maven.fabricmc.net`, `meta.quiltmc.org`, `maven.quiltmc.org`, `maven.neoforged.net`, `files.minecraftforge.net`, `maven.minecraftforge.net`, `api.adoptium.net`, `api.azul.com`, `cdn.azul.com`, `github.com`, `api.modrinth.com`. The older Mojang names are still used by 628 client and server downloads and 255 asset indexes. VERIFIED
- **TLS:** on the research PC, Python reported "certificate has expired" for `meta.quiltmc.org` and `maven.neoforged.net` while curl and OpenSSL accepted them. The servers are fine; the local Windows certificate store has an expired certificate for the new Let's Encrypt chain. Python passes that store to OpenSSL. `rustls-native-certs` imports the same store, so prefer `webpki-roots` or `rustls-platform-verifier`, and test both hosts. (The Python failure and the valid server chains are VERIFIED; the cause and any effect on Rust are UNVERIFIED.)
- Check SHA-1 for everything that has one. Download to a temporary file, then rename.

**Parser tests worth having** (each is a real file)

| Version | Tests |
| --- | --- |
| `26.4.1` | `default-user-jvm`, `versionRange`, entries without `rules`, natives subfolders |
| `26w14a` | April Fools with a normal-looking name |
| `26.1.1` | Release on April 1 |
| `1.14 Pre-Release 3` | Spaces in the ID |
| `22w18a` | Old and new natives together |
| `1.12.2` | `classifiers`, macOS duplicates |
| `1.8.9` | `${arch}` in natives |
| `1.6.4` | No `javaVersion`, `virtual` assets |
| `b1.7.3` | launchwrapper, `map_to_resources`, regex OS rule |
| NeoForge `26.4.1.7-beta` | 4-part version, no `outputs`, patched jar not in libraries |
| NeoForge `21.1.269` | `ignoreList` trap, 6 client processors |
| Forge `26.4.1-68.0.2` | Library made by a processor, empty `url` |
| Forge `1.7.10-10.13.4.1614-1.7.10` | Branch suffix, legacy format |
| Forge `1.12.2-14.23.5.2860` | New format with **zero** processors |

**Not verified, test first**

1. Starting the game for each era and loader.
2. The `ignoreList` fix.
3. Linux arm64 with stock LWJGL 3.4.3 on 26.4+.
4. The local proxy for old skins.
5. The complete Horizon path: prepare, session on stdin, play.
6. OptiFine's `Patcher` with a user-supplied jar.
7. Whether `min` and `max` in `versionRange` are inclusive.
