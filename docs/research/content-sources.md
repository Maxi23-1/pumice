# Content sources and server list sites

Research date: 2026-12-27. All live calls were made that day from one location, without credentials, with `User-Agent: pumice-launcher/0.1 (open source)`.

**How to read the tags**

| Tag | Meaning |
|---|---|
| `[VERIFIED live]` | I called the endpoint and saw this behaviour |
| `[VERIFIED docs]` | Read in the provider's own docs, terms or blog |
| `[VERIFIED source]` | Read in the provider's or launcher's source code, or in Mojang's `client.jar` 26.4.1 bytecode |
| `[VERIFIED mirror]` | CurseForge shape seen through the keyless public mirror `api.curse.tools`, not through the official host |
| `[UNVERIFIED]` | Inferred, from memory, or could not be checked |

Notes on terms of service are an engineer's reading, not legal advice.

## 0. Verdicts

| Source | Verdict | One-line reason |
|---|---|---|
| Modrinth API v2 | **INTEGRATE** (primary) | Documented, no key, 300 req/min, API licence covers apps |
| Modrinth server projects (`minecraft_java_server`) | **INTEGRATE** (primary server list) | 2,736 servers, rich filters; the address is only in the experimental v3 API |
| CurseForge | **INTEGRATE, without a key** | Through the public mirror `api.curse.tools`, a third party's favour (2.4); the official host with a key of one's own |
| Hangar API v1 | **INTEGRATE** | Documented public API, 20 req / 5 s |
| PaperMC Fill v3 (Paper, Folia, Velocity) | **INTEGRATE** | Documented; v2 is gone (HTTP 410) |
| Purpur, Fabric meta, NeoForge/Forge Maven, Mojang piston-meta | **INTEGRATE** | Keyless official endpoints |
| Spigot / CraftBukkit server | **INTEGRATE via BuildTools only** | Must be built on the user's machine |
| SpigotMC official API | **NOT USED** | It has no search and no download. Spiget has both |
| Spiget | **INTEGRATE** for free plugins | Its terms allow applications; paid resources only as a link (section 6) |
| dev.bukkit.org | **INTEGRATE through CurseForge** classId 5 | No separate API |
| CurseForge worlds (class 17) | **INTEGRATE** (primary for maps) | 6,880 worlds with versions, pictures and hashes (section 3) |
| GitHub releases of map makers | **INTEGRATE, a list of our own** | Eight maps with an open licence, each looked at (section 3) |
| hielkemaps.com | **INTEGRATE** | The author's own site; its terms allow the downloads (section 3) |
| Horizon registry | **INTEGRATE** for Rust Edition | Signed index with mods, shaders and packs (section 4) |
| Planet Minecraft (content and servers) | **NOT USED** | Every address answers with a Cloudflare challenge, also its feeds and its terms |
| minecraftmaps.com, mapcraft.me | **NOT USED** | The terms or `robots.txt` forbid it (section 3) |
| ShaderLabs | **NOT USED** | Wiki and Discord, not a file host |
| newminecraftservers.net | **INTEGRATE, optional secondary** | Documented public API that its terms allow; new, small operator |
| Lunar Client ServerMappings | **INTEGRATE** | Open data under MIT, "free to use for anything you wish" |
| LabyMod server-media | **NOT USED** | The repository has no licence |
| craftdex.net | **NOT USED** | Offers its data to developers, but its `robots.txt` forbids those very paths |
| findmcserver.com (official Mojang/GamerSafer list) | **LINK-OUT ONLY** | Terms forbid extraction by methods not expressly permitted |
| topg.org | **LINK-OUT ONLY** | Has a public MCP endpoint aimed at AI apps, not launchers; ask first |
| minecraft-mp.com, minecraftservers.org, minecraft-server-list.com, minecraftserver.buzz, mclist.io | **LINK-OUT ONLY** | Vote/owner APIs only, or no API |
| minecraft-server.net | **SKIP** | Now redirects to minecraftservers.org |
| minecraft-statistic.net | **SKIP** | Its API is officially disabled |
| mcsrvstat.us, mcstatus.io | **SKIP by default** | Status of one server, not lists; our own ping is better |

---

## 1. Modrinth

Docs: <https://docs.modrinth.com/api/>, OpenAPI <https://docs.modrinth.com/openapi.yaml> (v2.7.0). Terms: <https://modrinth.com/legal/terms>. Source: <https://github.com/modrinth/code>.

### 1.1 Basics

- Base URL `https://api.modrinth.com/v2`; staging `https://staging-api.modrinth.com/v2`. `[VERIFIED live]`
- No token is needed for public reads. `[VERIFIED live]`
- Rate limit: 300 requests/minute per IP, same with or without a token. Headers `X-Ratelimit-Limit`, `X-Ratelimit-Remaining`, `X-Ratelimit-Reset` (seconds). `[VERIFIED live + docs]`
- `User-Agent` must uniquely identify the app. Best form: `github_user/project/version (contact)`. Library default agents may be blocked. `[VERIFIED docs]` Requests with an empty agent currently still return 200, so this is not enforced today. `[VERIFIED live]`
- Handle HTTP 410 permanently: that is how old API versions will be retired. `[VERIFIED docs]`
- Store project IDs, not slugs. Slugs can change. `[VERIFIED docs]`
- Errors look like `{"error":"request_error","description":"...","details":["..."]}`. An unknown version hash returns 404 with an empty body. `[VERIFIED live]`
- Files are on `https://cdn.modrinth.com/data/{project}/versions/{version}/{file}`; the CDN sends `Accept-Ranges: bytes`. `[VERIFIED live]` No CDN rate limit is published. `[UNVERIFIED]`

**API v3 status.** Modrinth labels v3 "experimental" and says "Please do not use this API in production. It will be deprecated in the future." ([source](https://github.com/modrinth/code/blob/main/apps/labrinth/src/api_v3_description.md)) `[VERIFIED source]`. It answers publicly without a key. `[VERIFIED live]` Use v2 everywhere, and v3 only for server addresses (section 8.1), behind an adapter that can fail softly.

### 1.2 Search

`GET /v2/search?query=&facets=&index=&offset=&limit=`

| Param | Values | Status |
|---|---|---|
| `index` | `relevance` (default), `downloads`, `follows`, `newest`, `updated`. Anything else is a 400 | `[VERIFIED live]` |
| `limit` | default 10, max 100 (200 is clamped to 100). `limit=0` returns 1 result, although the docs say the minimum is 0 | `[VERIFIED live]` |
| `query` | max 256 characters | `[VERIFIED source]` |
| `facets` | JSON array of arrays: inner array = OR, outer = AND | `[VERIFIED live]` |

Facet string = `{field}{op}{value}` with `:` or `=`, `!=`, `>=`, `>`, `<=`, `<`. `[VERIFIED docs]`

```text
[["project_type:mod"],["categories:fabric"],["versions:1.21.1"],["environment:client_only","environment:client_only_server_optional"],["open_source:true"]]
```

That exact query returned 4,221 hits. `[VERIFIED live]`

| Facet | Notes | Status |
|---|---|---|
| `project_type` | `mod`, `modpack`, `resourcepack`, `shader`, `plugin`, `datapack`, `minecraft_java_server` | `[VERIFIED live]` (`GET /v2/tag/project_type`) |
| `all_project_types` | Matches any type the project has in any version. Use it so a mod that also ships as a datapack is found | `[VERIFIED docs + live]` |
| `categories` | Loaders are in here too: `categories:fabric` | `[VERIFIED live]` |
| `versions` | Minecraft versions | `[VERIFIED live]` |
| `environment` | Replaces `client_side` / `server_side`, which are deprecated but still work | `[VERIFIED docs + live]` |
| `open_source` | `true` / `false` | `[VERIFIED live]` |
| `license` | SPDX id, **case-sensitive**: `license:MIT` = 31,643 hits, `license:mit` = 0. The official docs example uses lower case and does not work | `[VERIFIED live]` |
| `disclosure_types` | New: `ai_content`, `ai_content_code`, `ai_content_assets`, `ai_content_text`, `ai_functionality`, `advertisements`, `epilepsy_triggers`, `system_interactions`, `telemetry`, `telemetry_opt_in`, `telemetry_opt_out`, `telemetry_always_active`, `derivative_work`, `paid_features`, `archived`. Exclude with `disclosure_types!=ai_content` | `[VERIFIED docs + live]` |
| `author`, `title`, `project_id`, `follows`, `downloads`, `created_timestamp`, `modified_timestamp` | Documented for special cases only | `[VERIFIED docs]` |

**Environment values** and what the legacy fields say for the same project:

| `environment` | `client_side` / `server_side` | Status |
|---|---|---|
| `client_and_server` | required / required | `[VERIFIED live + source]` |
| `singleplayer_only` | required / required (**trap**: looks installable on a dedicated server) | `[VERIFIED live + source]` |
| `client_only` | required / unsupported | `[VERIFIED live + source]` |
| `client_only_server_optional` | required / optional | `[VERIFIED live + source]` |
| `server_only`, `dedicated_server_only` | unsupported / required | `[VERIFIED live + source]` |
| `server_only_client_optional` | optional / required | `[VERIFIED live + source]` |
| `client_or_server`, `client_or_server_prefers_both` | optional / optional | `[VERIFIED live + source]` |
| `unknown` | unknown / unknown | `[VERIFIED source]` |

Plugins, datapacks, shaders and resource packs get fixed legacy values whatever their environment is. `[VERIFIED source]` `environment` is an **array** on projects and search hits, and a **string** on versions. `[VERIFIED live]` Accept unknown values without failing.

**New filter syntax (`new_filters`).** A text expression that the Modrinth site itself uses. It works on `/v2/search` and `/v3/search` `[VERIFIED live]`, but `openapi.yaml` does not mention it, so treat it as unstable. Grammar `[VERIFIED source]`:

- Operators `=`, `!=`, `>`, `>=`, `<`, `<=`, `IN [a, b]`, `NOT IN [a, b]`, `EXISTS`, `NOT EXISTS`, combined with `AND`, `OR`, `NOT` and parentheses (max depth 128).
- Values can be bare, or quoted with `'`, `"` or a backtick.
- Field names are the v3 ones: `project_types`, `game_versions`, `name` (not `project_type`, `versions`, `title`).
- If `new_filters` is present it wins over `filters` and `version`.

```text
project_types = mod AND categories IN [fabric] AND game_versions = 1.21.1 AND environment IN [client_only, client_only_server_optional] AND open_source = true
```

Same 4,221 hits as the facet version. `[VERIFIED live]` Recommendation: use `facets` for content, `new_filters` only for servers.

Trimmed search hit `[VERIFIED live]`:

```json
{"hits":[{"project_id":"P7dR8mSH","project_type":"mod","all_project_types":["mod"],"slug":"fabric-api",
 "author":"modmuss50","organization":null,"title":"Fabric API","description":"Lightweight and modular API...",
 "categories":["fabric","library"],"display_categories":["fabric","library"],"versions":["1.14","26.4.1"],
 "downloads":308769031,"follows":39018,"icon_url":"https://cdn.modrinth.com/data/P7dR8mSH/icon.png",
 "date_created":"2021-01-22T11:04:41Z","date_modified":"2026-12-22T14:27:21Z","latest_version":"xAFIszFy",
 "license":"Apache-2.0","client_side":"optional","server_side":"optional",
 "environment":["client_or_server_prefers_both"],"disclosure_types":[],"gallery":[],"featured_gallery":null,"color":12367004}],
 "offset":0,"limit":1,"total_hits":13066}
```

Surprise: `project_type:plugin` and `project_type:datapack` searches return hits whose own `project_type` is `mod`. Use `all_project_types` to decide what a hit can be. `[VERIFIED live]`

### 1.3 Projects, versions, dependencies

| Endpoint | Notes | Status |
|---|---|---|
| `GET /project/{id\|slug}` | New fields: `environment`, `raw_icon_url` | `[VERIFIED live]` |
| `GET /projects?ids=["a","b"]` | Bulk; result order is not the request order | `[VERIFIED live]` |
| `GET /project/{id}/version?loaders=["fabric"]&game_versions=["1.21.1"]&featured=&include_changelog=false` | Array parameters are JSON strings. `include_changelog=false` is strongly recommended by Modrinth | `[VERIFIED live + docs]` |
| `GET /version/{id}`, `GET /versions?ids=[...]` | | `[VERIFIED live / docs]` |
| `GET /project/{id}/dependencies` | `{projects, versions}` over **all** versions (Iris: 1 project, 87 versions). Too broad for installs; use the version's own `dependencies` | `[VERIFIED live]` |

```json
{"id":"P6SEPTir","project_id":"AANobbMI","name":"Sodium 0.8.15 for Fabric 1.21.1","version_number":"mc1.21.1-0.8.15-fabric",
 "game_versions":["1.21.1"],"loaders":["fabric"],"environment":"client_only","version_type":"release","status":"listed",
 "date_published":"2026-12-08T16:07:21Z","files":[{"id":"nKm9UD6m","primary":true,"size":1578370,"file_type":null,
 "filename":"sodium-fabric-0.8.15+mc1.21.1.jar",
 "url":"https://cdn.modrinth.com/data/AANobbMI/versions/P6SEPTir/sodium-fabric-0.8.15%2Bmc1.21.1.jar",
 "hashes":{"sha1":"b3010f80fdc0d2b152bdf8185a614b55a910a455","sha512":"76c151de..."}}],"dependencies":[]}
```

Dependency object: `{"version_id":"SMxNOGZ6"|null,"project_id":"AANobbMI"|null,"file_name":null,"dependency_type":"required"}`. `[VERIFIED live]` Types: `required`, `optional`, `incompatible`, `embedded` (`embedded` seen live on modpacks, the others from docs). `[VERIFIED docs]`

### 1.4 Hash lookup and bulk update

All `POST` with JSON. `algorithm` is `sha1` or `sha512`.

| Endpoint | Body | Returns | Status |
|---|---|---|---|
| `GET /version_file/{hash}?algorithm=sha1` | - | One version, or 404 | `[VERIFIED live]` |
| `POST /version_files` | `{"hashes":[...],"algorithm":"sha1"}` | Map hash -> version. Unknown hashes are left out | `[VERIFIED live]` |
| `POST /version_files/update` | adds `"loaders":["fabric"],"game_versions":["1.21.1"]` and optional `"version_types":["release"]` | Map hash -> newest matching version | `[VERIFIED live]` |
| `POST /version_files/update_many` | as above | Map hash -> **array** of versions | `[VERIFIED live]`, undocumented |
| `POST /version_files/update_individual` | `{"algorithm":"sha1","hashes":[{"hash":"..","loaders":[..],"game_versions":[..]}]}` | Per-file filters | `[VERIFIED live]`, undocumented |
| `POST /version_file/project` (singular) | `{"hashes":[..],"algorithm":".."}` | Map hash -> project | `[VERIFIED live]`, undocumented; the plural path is a 404 |

In v3, `update_individual` ignores `game_versions` and expects `loader_fields`. `[VERIFIED live + source]`

### 1.5 Tags

`GET /tag/{category,loader,game_version,license,project_type,side_type}` `[VERIFIED live]`

- `category`: `{icon (SVG), name, project_type, header}`. Headers: `categories`, `features`, `resolutions`, `performance impact`, and four `minecraft_server_*` groups (section 8.1).
- `loader`: `{icon, name, supported_project_types}`. Includes `fabric, forge, neoforge, quilt, legacy-fabric, ornithe, babric, bta-babric, nilloader, java-agent, liteloader, modloader, rift, paper, purpur, folia, spigot, bukkit, bungeecord, velocity, waterfall, sponge, geyser, iris, optifine, canvas, vanilla, datapack, minecraft`.
- `game_version`: `{version, version_type, date, major}`, 936 entries, newest first. Current release is `26.4.1`: Minecraft now uses year-based numbers, so never assume a `1.` prefix.

### 1.6 `.mrpack` format

Spec: <https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack> (updated 2026-10-07). All rows `[VERIFIED docs]`; a real pack (Fabulously Optimized 6.5.0) matched. `[VERIFIED live]`

- ZIP with `modrinth.index.json` at the root, UTF-8.
- Fields: `formatVersion` (1), `game` (`minecraft`), `versionId`, `name`, `summary?`, `files[]`, `dependencies{}`.
- `files[]`: `path`, `hashes` (sha1 **and** sha512 required), `env?` (`client` and `server`, each `required|optional|unsupported`), `downloads[]` (HTTPS), `fileSize`.
- `dependencies` keys: `minecraft`, `forge`, `neoforge`, `fabric-loader`, `quilt-loader`. More may be added at any time.
- Allowed download hosts on Modrinth: `cdn.modrinth.com`, `github.com`, `raw.githubusercontent.com`, `gitlab.com`. Other launchers SHOULD keep their own whitelist. Follow at least 3 redirects.
- Folders: `overrides/` first, then `client-overrides/` (client) or `server-overrides/` (dedicated server) on top.
- Security: reject paths containing `..`, a drive letter, or a leading `/` or `\`. Apply the same check to zip entries in the overrides folders. Prism fixed that bug for CurseForge overrides in [11.1.1](https://github.com/PrismLauncher/PrismLauncher/pull/6183).

```json
{"formatVersion":1,"game":"minecraft","versionId":"6.5.0","name":"Fabulously Optimized",
 "dependencies":{"fabric-loader":"0.19.3","minecraft":"1.21.1"},
 "files":[{"path":"mods/BetterGrassify-1.8.6+fabric.1.21.1.jar","fileSize":87323,
  "env":{"client":"required","server":"required"},"hashes":{"sha1":"f006203d...","sha512":"8fe9bf1d..."},
  "downloads":["https://cdn.modrinth.com/data/m5T5xmUy/versions/YsneqxBZ/BetterGrassify-1.8.6%2Bfabric.1.21.1.jar"]}]}
```

### 1.7 Terms for third-party launchers

Terms last modified 2026-08-13. `[VERIFIED docs]`

- The API licence lets you "download, display, query, create, edit, and delete the User Generated Content on the Service via their own services, such as their websites and/or applications". It is limited and revocable, and you indemnify Modrinth.
- A separate clause limits the Service to "personal, non-commercial use", and another bans robots and spiders. A free open-source launcher using the API fits the API licence. If Pumice ever earns money, ask Modrinth first.
- Modrinth names and logos need written permission. Plain text such as "from Modrinth" is safer than the logo.
- The Modrinth App library (`packages/app-lib`) is GPL-3.0-only. Do not copy code from it unless Pumice's licence is compatible. `[VERIFIED source]`

**Download attribution header.** The Modrinth App and Prism send `modrinth-download-meta: {"reason":"standalone|dependency|modpack|update","game_version":"1.21.1","loader":"fabric","dependent_on":"<id>"}` to `cdn.modrinth.com`. `[VERIFIED source]` The CDN accepts it from us (206). `[VERIFIED live]` It is not in the public docs. Sending it truthfully is good for creators and optional.

### 1.8 Modrinth App features worth knowing

- **Shared instances** (2026-07-24, [post](https://modrinth.com/news/article/shared-instances/)): invite by username or link; shares name, icon, content and chosen config files; recipients review updates before play; files not on Modrinth are flagged. Needs a Modrinth account. `[VERIFIED docs]` Backend is `https://shared-instances.modrinth.com/v1/instances/...`, first-party and undocumented. `[VERIFIED source]` Do not integrate; build our own or use `.mrpack`.
- **Synced options** (2026-09-07, [post](https://modrinth.com/news/article/sync-settings/)): local two-way sync between instances of `options.txt` (per setting), `servers.dat`, resource packs (off by default), command history and creative hotbars, with per-instance overrides. It is entirely local, so Pumice can offer the same without any API. `[VERIFIED docs]`
- **Linked server instances** (2026-03-04, [post](https://modrinth.com/news/article/introducing-server-projects/)): joining a server project creates an instance that follows the server's required version. `[VERIFIED docs]`

---

## 2. CurseForge Core API

Docs: <https://docs.curseforge.com/rest-api/>. Terms: <https://support.curseforge.com/support/solutions/articles/9000207405-curse-forge-3rd-party-api-terms-and-conditions> (2024-08-14).

### 2.1 Access

- Base URL `https://api.curseforge.com`, header `x-api-key`. Without a key: 403 with an empty body. `[VERIFIED live + docs]`
- **Getting a key:** apply through the form linked from [this article](https://support.curseforge.com/support/solutions/articles/9000208346-about-the-curseforge-api-and-how-to-apply-for-a-key). Overwolf reviews impact on author earnings, load on their CDN, and respect for author consent, then emails the key. `[VERIFIED docs]` Accounts that are not game developers and did not request a key get deleted. `[VERIFIED docs]`
- No numeric rate limit is published, only "a certain quota" at Overwolf's discretion. `[VERIFIED docs]`

### 2.2 Big change: file downloads need the key too

[CurseForge blog, 2026-06-10](https://blog.curseforge.com/introducing-api-key-authentication-for-curseforge-file-downloads/):

- `https://edge.forgecdn.net/files/{id}/{subId}/{file}` accepts the key as header `x-api-key` (preferred) or `?api-key=`. It was announced as **required from 2026-07-16**, with 401 `{"error":"Unauthorized","message":"A valid api-key is required."}` otherwise. `[VERIFIED docs]`
- What I saw on 2026-12-27: without a key, `edge` still returned a **302 to `mediafilez.forgecdn.net`**, which served the file. Enforcement was not visible from here. `[VERIFIED live]` Do not rely on that, and do not hard-code `mediafilez` to get around the key.
- `edge` answers **404 to a request with a `Range` header**, while `mediafilez` supports ranges. For resumable downloads, resolve the redirect first, then send `Range` to the final URL. `[VERIFIED live]`
- Prism has sent the key to `edge.forgecdn.net` since 2026-06-17 ([PR 5671](https://github.com/PrismLauncher/PrismLauncher/pull/5671)). `[VERIFIED source]`

### 2.3 Terms that matter

All `[VERIFIED docs]`.

- The key is "non-transferable and may not be shared with any third party".
- You may not "save or cache any data obtained through the API". Keep responses in memory for the session only; store IDs and hashes of what the user installed.
- You may not conceal your identity or location, "including accessing the API through a proxy server or VPN". A Pumice-run proxy that hides the key needs Overwolf's written approval.
- You may not build "any product or service that competes, directly or indirectly" with CurseForge. A launcher is arguably close to that line; describe Pumice honestly in the application.
- Overwolf can end access to an app with 30 days' notice, without cause.
- **Distribution toggle** ([article](https://support.curseforge.com/support/solutions/articles/9000207877-project-distribution-toggle)): authors can turn off third-party distribution, and downloads made through third parties do not count for author rewards.

**Blocked files.** Treat a file as blocked if `allowModDistribution` is `false` **or** `downloadUrl` is null or empty. Do not build the CDN URL by hand.

- Check both fields: I saw a project with `allowModDistribution: false` whose response still had a URL. `[VERIFIED mirror]` I did not see a null `downloadUrl` myself. `[UNVERIFIED]` Prism treats a missing or invalid URL as blocked. `[VERIFIED source]`
- First look for the same SHA-1 on Modrinth (`POST /v2/version_files`), as Prism does. `[VERIFIED source]`
- Otherwise open `links.websiteUrl` + `/files/{fileId}` in the browser `[UNVERIFIED]` for that path, watch the Downloads folder, and match by SHA-1.

### 2.4 May an open-source app embed a key?

- Read strictly, no: publishing the key in a repo, or in a binary it can be extracted from, discloses it to third parties.
- In practice, Prism and ATLauncher both commit their keys in plain text in public source, and tell forks to replace or blank them. Prism disables the feature when the key is empty and has a user override setting. `[VERIFIED source]` Their keys were issued to them. **Pumice must never use them.**

**Decision (27 December 2026): no key at all, through `api.curse.tools`**

The maintainer of Pumice decided that nobody should have to get a key. Pumice therefore asks the public mirror
`https://api.curse.tools/v1/...`, which answers the same paths and shapes as the official API without a key.

- What it answers `[VERIFIED live]`: search (including Bukkit plugins, class 5, `gameVersions` and `modLoaderTypes`), projects one by one
  and in bulk, files, categories, descriptions, changelogs, fingerprints. 0.5 to 1.8 s per question.
- Its `robots.txt` allows everything for everybody. `[VERIFIED live]` I found **no documentation, no terms and no promise** that it stays. `[VERIFIED live]`
- **The tension, plainly:** whoever runs it holds a key, and the terms in 2.3 forbid key holders to pass it on or to put a proxy in front.
  Overwolf can close it any day, and may not like launchers that use it. Pumice holds no key, so it breaks no agreement of its own, but it
  does depend on somebody else's. The clean way is still an own agreement with Overwolf (section 10).
- So Pumice is built to lose it: short time limits, two attempts, a rest of one minute after two failures, answers kept in memory for five
  minutes and never on disk, and no other source ever waits for it.
- People who have a key of their own can enter it under "Advanced". Then the official host is asked and the mirror is not. The key is kept
  in the keychain and goes to `api.curseforge.com` and `edge.forgecdn.net` only.
- Never used: keys of other launchers.
- Files come from the CDN of CurseForge itself, at the address the API gives, and are checked against its hashes.

### 2.5 IDs and enums

`gameId` = 432. Classes from `GET /v1/categories?gameId=432&classesOnly=true` `[VERIFIED mirror]`:

| classId | Section | classId | Section |
|---|---|---|---|
| 6 | Mods | 17 | Worlds |
| 4471 | Modpacks | 6945 | Data Packs |
| 12 | Resource Packs | 5 | Bukkit Plugins |
| 6552 | Shaders | 4559 | Addons (Bedrock) |
| 4546 | Customization | | |

`[VERIFIED docs]` for all enums below.

- `modLoaderType`: 0 Any, 1 Forge, 2 Cauldron, 3 LiteLoader, 4 Fabric, 5 Quilt, 6 NeoForge
- `sortField`: 1 Featured, 2 Popularity, 3 LastUpdated, 4 Name, 5 Author, 6 TotalDownloads, 7 Category, 8 GameVersion, 9 EarlyAccess, 10 FeaturedReleased, 11 ReleasedDate, 12 Rating. `sortOrder`: `asc` / `desc`
- `releaseType`: 1 Release, 2 Beta, 3 Alpha
- `relationType`: 1 EmbeddedLibrary, 2 Optional, 3 Required, 4 Tool, 5 Incompatible, 6 Include
- hash `algo`: 1 SHA-1, 2 MD5

### 2.6 Endpoints

`[VERIFIED docs]`

| Endpoint | Notes |
|---|---|
| `GET /v1/mods/search` | `gameId` (required), `classId`, `categoryId`, `categoryIds=[1,2]` (max 10), `gameVersion`, `gameVersions=["1.21.1"]` (max 4), `searchFilter`, `sortField`, `sortOrder`, `modLoaderType` (needs `gameVersion`), `modLoaderTypes=[Forge,Fabric]` (max 5), `gameVersionTypeId`, `authorId`, `primaryAuthorId`, `slug` (with `classId` = unique), `index`, `pageSize` (max 50; `index + pageSize <= 10000`) |
| `GET /v1/mods/{id}`, `POST /v1/mods` `{"modIds":[..]}` | |
| `GET /v1/mods/{id}/files?gameVersion=&modLoaderType=&index=&pageSize=` | |
| `GET /v1/mods/{id}/files/{fileId}`, `/changelog`, `/download-url` | |
| `POST /v1/mods/files` `{"fileIds":[..]}` | Bulk: use it for modpacks |
| `POST /v1/fingerprints/432` `{"fingerprints":[..]}` | |
| `GET /v1/categories?gameId=432&classId=6` | |
| `GET /v1/minecraft/version`, `/v1/minecraft/modloader` | |

Trimmed `[VERIFIED mirror]`:

```json
{"data":[{"id":238222,"gameId":432,"classId":6,"name":"Just Enough Items (JEI)","slug":"jei",
 "links":{"websiteUrl":"https://www.curseforge.com/minecraft/mc-mods/jei"},"downloadCount":661998963,
 "allowModDistribution":true,"mainFileId":9885462,
 "latestFiles":[{"id":3040523,"modId":238222,"displayName":"jei_1.12.2-4.16.1.301.jar","fileName":"jei_1.12.2-4.16.1.301.jar",
  "releaseType":1,"fileStatus":4,"hashes":[{"value":"3045e844...","algo":1},{"value":"1dee4be9...","algo":2}],
  "fileLength":653211,"downloadUrl":"https://edge.forgecdn.net/files/3040/523/jei_1.12.2-4.16.1.301.jar",
  "gameVersions":["1.12.2"],"dependencies":[],"isServerPack":false,"fileFingerprint":3089143260}]}],
 "pagination":{"index":0,"pageSize":1,"resultCount":1,"totalCount":1}}
```

`gameVersions` mixes Minecraft versions, loaders and sides (`["1.21","Client","1.21.1","NeoForge","Server"]`). `[VERIFIED mirror]`

### 2.7 Fingerprint algorithm

MurmurHash2 32-bit over the file **after removing bytes 9, 10, 13 and 32** (tab, LF, CR, space), seed 1. `[VERIFIED live]`: my implementation of the JEI jar downloaded from Modrinth gave 1689620462, equal to CurseForge's `fileFingerprint` for file 9882346.

```text
d = bytes without {9,10,13,32};  m = 0x5bd1e995;  h = 1 XOR len(d)      (all u32, wrapping)
for each full 4-byte little-endian word k:  k*=m; k^=k>>24; k*=m;  h*=m; h^=k
if tail:  h ^= tail bytes as little-endian;  h *= m
h ^= h>>13;  h *= m;  h ^= h>>15
```

### 2.8 Modpack zip (`manifest.json`)

Read from Prism's parser. `[VERIFIED source]` I found no official format page, and did not open a real CurseForge pack. `[UNVERIFIED]`

```json
{"manifestType":"minecraftModpack","manifestVersion":1,"name":"Pack","version":"1.0","author":"Someone","overrides":"overrides",
 "minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.2.0","primary":true}],"recommendedRam":6144},
 "files":[{"projectID":238222,"fileID":3040523,"required":true}]}
```

- Reject any other `manifestType` or `manifestVersion`. `overrides` defaults to `overrides`; `required` defaults to `true`.
- Loader id is `{loader}-{version}`, split on the **first** `-`. NeoForge for 1.20.1 may be `neoforge-1.20.1-47.1.x`: strip `1.20.1-`.
- Some manifests have trailing dots in `minecraft.version`; trim them.
- Files have no path or hash. Resolve with `POST /v1/mods/files` plus the project's `classId`, then choose `mods`, `resourcepacks`, `shaderpacks` or `datapacks`.

---

## 3. Maps

Looked at on 2026-12-27, with plain requests and no attempt to get around a refusal.

| Site | What was found | Verdict |
|---|---|---|
| CurseForge, class 17 | 6,880 worlds. Categories: Adventure 248, Creation 249, Game Map 250, Parkour 251, Puzzle 252, Survival 253, Modded World 4464. In the 200 most downloaded all files are `.zip` with hashes; 31 authors do not allow downloads by other programs and 66 have no pictures `[VERIFIED live]` | **INTEGRATE** through the mirror of section 2.4. For the 31, the page opens and Pumice waits for the file |
| Modrinth | No project type or tag for maps (`/tag/project_type`). A handful exist as modpacks `[VERIFIED live]` | Nothing to search |
| hielkemaps.com | `robots.txt` allows everything. The terms allow downloading for personal, non-commercial use and say nothing against programs. 11 parkour maps as direct `.zip`, no checksum. Page with map version and Minecraft version `[VERIFIED live]` | **INTEGRATE**. Files come only from its own host over https and are read before use |
| GitHub | Searching by topic gives data packs, tools and unfinished things. Some makers publish finished maps as releases, with SHA-256 digests since 2025. 60 questions an hour without an account `[VERIFIED live]` | **INTEGRATE** the list in `crates/pumice-content/src/makers.json`: published by its author, open licence, holds a `level.dat`. Answers are kept for six hours |
| Planet Minecraft | `robots.txt`, RSS feeds, `api.` and the terms all answer 403 with a Cloudflare challenge `[VERIFIED live]` | **NOT USED** |
| minecraftmaps.com | Its terms forbid "any automated means to access the Site or collect any information"; `robots.txt` closes `/api/` and `/search` `[VERIFIED docs]` | **NOT USED** |
| mapcraft.me | `robots.txt` closes `/files/`, which is where the downloads are; no terms page `[VERIFIED live]` | **NOT USED** |
| mcmap.net | Answered 503 `[VERIFIED live]` | **NOT USED** |

A world opens in the version that saved it and in newer ones. Pumice compares twice: with what the catalogue says before
the download, and with `Data.Version.Name` in `level.dat` before anything is put in place. Worlds saved before 1.9 do not
say their version.

## 4. Shaders, and what Rust Edition can load

- Java shader packs come from Modrinth `project_type:shader` (facets `iris`, `optifine`, `canvas`, `vanilla`; performance `potato`, `low`, `medium`, `high`, `screenshot`) and CurseForge class 6552.
- shaderLABS is a wiki (<https://shaderlabs.org/wiki/Main_Page>) and a Discord for people who write shaders. It hosts no packs, and `robots.txt` allows only `/wiki/`. `[VERIFIED live]` Not used.
- Horizon (Rust Edition) loads its own `.hshader` files and packs with a `shaders/` folder made for Iris or OptiFine. Its documentation names Complementary, BSL and Sildur's as tested and marks such packs as partly supported: some effects may be missing. One pack runs at a time. `[VERIFIED docs]`
- It also loads the resource packs and data packs of the Minecraft version it was made for, and worlds of the Java Edition. `[VERIFIED docs]`
- Its registry (`playhorizon.dev/mods`, a signed index) had 554 mods, 21 shaders of its own, Java shader packs, 6 resource packs, 3 data packs and 4 modpacks on 2026-12-27. `[VERIFIED live]` Mods exist nowhere else; a search on GitHub gave a few loose files. 436 of the mods come as source with full access. They are compiled on the computer against the installed build, so only adding one tells whether it works; Discover lists them all and their page says so.
- Horizon's own launcher offers the shaders, resource packs and data packs of Modrinth, and mods only from its registry. Pumice does the same and adds CurseForge.

## 5. Hangar: INTEGRATE

OpenAPI: <https://hangar.papermc.io/v3/api-docs/public>. Base `https://hangar.papermc.io/api/v1`.

- Public, no key. Rate limit 20 requests / 5 seconds with some initial slack. "If applicable, always cache responses." Set a meaningful `User-Agent`. Routes not in the spec are internal: do not use them. `[VERIFIED docs]`
- `robots.txt` disallows `/api`, which is aimed at crawlers; the API docs explicitly permit API use. `[VERIFIED live + docs]`

| Endpoint | Notes | Status |
|---|---|---|
| `GET /projects` | `query` (`q` is deprecated), `platform=PAPER\|VELOCITY\|WATERFALL`, `version` (platform version), `category`, `tag`, `license`, `owner`, `member`, `sort`, `prioritizeExactMatch`, `limit`, `offset` | `[VERIFIED live + docs]` |
| `GET /projects/{slugOrId}` | The `{author}/{slug}` form still exists | `[VERIFIED docs]` |
| `GET /projects/{slugOrId}/versions` | `channel=Release`, `platform`, `platformVersion`, `includeHiddenChannels`, `limit`, `offset` | `[VERIFIED live]` |
| `GET /projects/{slugOrId}/latestrelease`, `/latest?channel=` | Plain-text version name | `[VERIFIED live]` |
| `GET /projects/{slug}/versions/{name}/{platform}/download` | 301 to `hangarcdn.papermc.io` | `[VERIFIED live]` |
| `GET /versions/hash/{sha256}` | Project for a file hash: good for update checks | `[VERIFIED live]` |
| `GET /platforms/{platform}/versions` | | `[VERIFIED live]` |

- `sort`: `views`, `downloads`, `newest`, `stars`, `updated`, `recent_downloads`, `recent_views`, `slug`. **Ascending by default; prefix `-` for descending** (`sort=-downloads`). `[VERIFIED live]`
- The docs give a max `limit` of 25; the server accepted up to 50. `[VERIFIED live]` Stay at 25.
- Hashes are **SHA-256 only**. A platform's `downloadUrl` can point to another platform's folder when the jar is shared. If `externalUrl` is set, `fileInfo` and `downloadUrl` are null and it is link-out. `[VERIFIED live]` for the first two, `[UNVERIFIED]` for the external case.

```json
{"pagination":{"count":49,"limit":1,"offset":0},"result":[{"id":36441,"projectId":31,"name":"5.13.2","channel":{"name":"Release"},
 "downloads":{"PAPER":{"fileInfo":{"name":"ViaVersion-5.13.2.jar","sizeBytes":6612292,"sha256Hash":"76868b1f..."},"externalUrl":null,
  "downloadUrl":"https://hangarcdn.papermc.io/plugins/ViaVersion/ViaVersion/versions/5.13.2/PAPER/ViaVersion-5.13.2.jar"}},
 "pluginDependencies":{"PAPER":[{"name":"ViaBackwards","projectId":12,"required":false,"externalUrl":null,"platform":"PAPER"}]},
 "platformDependencies":{"PAPER":["1.10","26.4"]},"reviewState":"unreviewed"}]}
```

## 6. SpigotMC, Spiget, Bukkit

**SpigotMC official API** ([README](https://github.com/SpigotMC/XenforoResourceManagerAPI)): `https://api.spigotmc.org/simple/0.2/index.php?action=...`

- Actions: `listResources` (`category`, `page`, `limit` max 20, `order`, `direction`), `getResource&id=`, `getResourcesByAuthor`, `listResourceCategories`, `getResourceUpdate(s)`, `getResourceVersion(s)`, `getAuthor`, `findAuthor`. `[VERIFIED docs]`; `getResource` and `listResources` `[VERIFIED live]`.
- There is **no text search and no file download** action. `external_download_url` is filled for some resources. `[VERIFIED docs + live]`
- Plain-text latest version: `https://api.spigotmc.org/legacy/update.php?resource={id}`. `[VERIFIED live]`
- Site terms ban scraping and "any robot, spider, crawler, scraper or other automated means or interface not provided by us". `[VERIFIED docs]` So use only this API, never the HTML.
- Verdict: not used. Spiget answers the same questions and more.

**Spiget** `https://api.spiget.org/v2`: alive (93,045 resources; last fetch the same day). `[VERIFIED live]`

- `GET /search/resources/{q}?field=name&size=&page=&sort=-downloads`, `/resources/{id}`, `/resources/{id}/versions/latest`, `/resources/{id}/download` (302 for external files). `[VERIFIED live]`
- [Terms](https://legal.inventivetalent.org/terms) allow private and commercial use with an identifying `User-Agent`, but say the plugin data belongs to others and "we can't grant you any rights to it". `[VERIFIED docs]` No numeric rate limit found. `[UNVERIFIED]`
- Decision (27 December 2026): INTEGRATE for free resources. The plugins belong to their authors, who publish them for download; Pumice shows who
  made them, links the page and changes nothing. Paid resources are never downloaded, only linked.
- **Only the newest file** is on `https://cdn.spiget.org/file/spiget-resources/{id}.jar` (ranges work, 404 when it does not have it). Older versions
  redirect to spigotmc.org, which is behind a bot check: Pumice opens the page and does not try to get past it. `[VERIFIED live]`
- Resources with an external link: a GitHub release, Modrinth or Hangar is followed; anything else is a page to open. `[VERIFIED live]`
- Spiget publishes **no hashes**. Pumice checks that the file is a readable jar with a `plugin.yml` or `paper-plugin.yml` and records its own hash.
  Releases on GitHub do carry a `sha256` digest, which is checked. `[VERIFIED live]`
- Ask with `fields=`: icons come as base64 in every record otherwise. `X-Page-Count` tells the number of pages. `[VERIFIED live]`

**dev.bukkit.org** is CurseForge's Bukkit site. `robots.txt` disallows `/api/`. `[VERIFIED live]` Use CurseForge class 5. `[VERIFIED mirror]`

## 7. Server software

### 7.1 PaperMC Fill v3 (Paper, Folia, Velocity, Waterfall)

Docs: <https://docs.papermc.io/misc/downloads-service/>. Base `https://fill.papermc.io/v3`.

- **The old `api.papermc.io/v2` is gone**: 410 `{"ok":false,"error":"sunset",...}`. `[VERIFIED live]`
- `User-Agent` must identify the software, not be generic, and **include a contact URL or email**. `[VERIFIED docs]` Not enforced today: our agent, curl's and an empty one all got 200. `[VERIFIED live]` Use the public repository URL: `pumice-launcher/0.1.0 (https://github.com/ORG/pumice)`.

| Endpoint | Status |
|---|---|
| `GET /projects` -> `folia`, `paper`, `travertine`, `velocity`, `waterfall` | `[VERIFIED live]` |
| `GET /projects/{p}` -> `versions` grouped by family, newest first | `[VERIFIED live]` |
| `GET /projects/{p}/versions` and `/versions/{v}` -> support status, minimum Java, recommended JVM flags, build ids | `[VERIFIED live]` |
| `GET /projects/{p}/versions/{v}/builds?channel=STABLE` -> newest first | `[VERIFIED live]` |
| `GET /projects/{p}/versions/{v}/builds/latest` -> newest of **any** channel | `[VERIFIED live]` |

```json
{"id":133,"time":"2026-12-12T19:24:53Z","channel":"STABLE","downloads":{"server:default":{
 "name":"paper-1.21.11-133.jar","size":54844192,"checksums":{"sha256":"2b1e11c0..."},
 "url":"https://fill-data.papermc.io/v1/objects/2b1e11c0.../paper-1.21.11-133.jar"}}}
```

- Paper 26.4.1, the current Minecraft release, has **no `STABLE` build yet** (16 `ALPHA`, 4 `BETA`): `?channel=STABLE` returns `[]`. The newest version with stable builds is 26.3. Handle the empty list, and warn before using other channels. `[VERIFIED live]`
- Folia's newest is 26.3. Waterfall and Travertine are `UNSUPPORTED` (Waterfall ended 2024-03-26): hide them for new servers. `[VERIFIED live]`
- Use `java.version.minimum` (26.x needs Java 25) and `java.flags.recommended`. `[VERIFIED live]`

### 7.2 Other server jars

| Software | Endpoints | Status |
|---|---|---|
| Purpur | `https://api.purpurmc.org/v2/purpur`, `/{mc}`, `/{mc}/latest`, `/{mc}/{build}/download`. **MD5 only**, no SHA | `[VERIFIED live]` |
| Vanilla | `https://piston-meta.mojang.com/mc/game/version_manifest_v2.json` -> version JSON -> `downloads.server` (`sha1`, `size`, `url`) and `javaVersion.majorVersion` (25 for 26.4.1) | `[VERIFIED live]` |
| Fabric | `https://meta.fabricmc.net/v2/versions/loader/{mc}/{loader}/{installer}/server/jar` returns a launcher jar; also `/v2/versions/loader/{mc}/{loader}/server/json`. The installer versions now start with 2.x (2.0.1) | `[VERIFIED live]` |
| Fabric installer CLI | `java -jar fabric-installer.jar server -dir <d> -mcversion <v> -loader <l> -downloadMinecraft` | `[VERIFIED live]` |
| NeoForge | List: `https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge`. Latest: `https://maven.neoforged.net/api/maven/latest/version/releases/net/neoforged/neoforge?filter=21.1.`. Installer: `https://maven.neoforged.net/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar` | `[VERIFIED live]` |
| Forge | `https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json` (`{mc}-latest`, `{mc}-recommended`); `https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{f}/forge-{mc}-{f}-installer.jar` | `[VERIFIED live]` |

Also offered since 2026-12-27, each from the download interface of its project: Leaf, Pufferfish, DivineMC, Leaves, Canvas, Arclight, Mohist, Youer and
Sponge. The addresses are in `crates/pumice-hosting/src/software/upstream.rs`. Left out: Magma
(marked as ended), CatServer (last release 2023), Banner (last build June 2025), MultiPaper (last release 2022), Ketting (only 1.20.1, like Mohist and
Arclight), Silkard (hardly known), proxies such as Velocity (not a server to play on), and mcjars (offers copies of the files, no published terms).

- Both Forge and NeoForge installers: `java -jar installer.jar --installServer <dir>`. NeoForge also has `--server-jar` (starter jar for hosts that only run `java -jar`). `[VERIFIED live]` from `--help`.
- NeoForge creates `run.bat`, `run.sh` and `user_jvm_args.txt`. `[VERIFIED docs]` ([guide](https://docs.neoforged.net/user/docs/server/)) Read the java arguments from those files instead of running the scripts, so Pumice controls the process. `[UNVERIFIED]` recommendation.
- NeoForge numbering: `21.1.x` for 1.21.1, `26.4.1.x` for 26.4.1 and `26.4.0.x` for 26.4. The newest 26.4.1 builds are `-beta`. `[VERIFIED live]`

### 7.3 EULA

- On its first run the server stops with `eula=false` in `eula.txt`; the operator must change it to `true`. `[VERIFIED docs]`
- Pumice must show the link <https://www.minecraft.net/eula> and write `eula=true` only after the user explicitly agrees. Never pre-tick it.
- Mojang forbids distributing its files, and requires downloads "from a source that we authorize". `[VERIFIED docs]` Never bundle or re-host server jars; always download from the URLs above.

### 7.4 Spigot and CraftBukkit

- Prebuilt jars cannot be redistributed. The [BuildTools wiki](https://www.spigotmc.org/wiki/buildtools/) says the 2014 DMCA request is the reason and "BuildTools is our legal workaround". `[VERIFIED docs]`
- Flow: download `https://hub.spigotmc.org/jenkins/job/BuildTools/lastSuccessfulBuild/artifact/target/BuildTools.jar` (follow the 301), then `java -jar BuildTools.jar --rev 26.4.1`. CraftBukkit needs `--compile craftbukkit`. New versions fetch Git by themselves. `[VERIFIED docs]`; URL and redirect `[VERIFIED live]`.
- Versions and Java range: `https://hub.spigotmc.org/versions/{mc}.json`, for example `"javaVersions":[69,71]`. `[VERIFIED live]` Those are class-file numbers: 69 = Java 25, 71 = Java 27.
- Never use sites offering prebuilt Spigot jars. Recommend Paper by default; it runs Spigot plugins.

---

## 8. Server lists

### 8.1 Modrinth server projects: INTEGRATE (primary)

Launched 2026-03-04. 2,736 listings, 1,726 with a current ping. Servers that stay unreachable are removed from discovery. `[VERIFIED live + docs]`

**Which API?**

- `GET /v2/search` with `project_type:minecraft_java_server` works, but its hits have **no address, player count, region or languages**. `[VERIFIED live]`
- `GET /v2/project/{id}` also has no address. It even reports `project_type: "modpack"` for modded servers. `[VERIFIED live]`
- Only **v3** has those fields. `[VERIFIED live]` v3 is experimental (section 1.1), so isolate it, parse defensively, and fall back to link-out if it changes.

**Request**

```text
GET https://api.modrinth.com/v3/search
  ?new_filters=project_types = minecraft_java_server AND minecraft_java_server.ping.data EXISTS
               AND minecraft_server.region IN [south_america] AND minecraft_server.languages IN [es]
  &index=minecraft_java_server.ping.data.players_online&offset=0&limit=20
```

`POST /v3/search` takes the same keys as a JSON body, with `limit` and `offset` as **strings**. `[VERIFIED live]`

| Filter | Field | Values |
|---|---|---|
| Online / offline | `minecraft_java_server.ping.data` | `EXISTS` / `NOT EXISTS` |
| Vanilla / modded | `minecraft_java_server.content.kind` | `vanilla`, `modpack` |
| Region | `minecraft_server.region` | `us_east`, `us_west`, `europe`, `asia`, `australia`, `south_america`, `middle_east`, `russia` |
| Language | `minecraft_server.languages` | ISO 639-1 codes |
| Tags | `categories` | see below |
| Game version | `game_versions` for modded, `minecraft_java_server.content.supported_game_versions` for vanilla | query **both** with `OR` |

All rows `[VERIFIED live]` or `[VERIFIED source]`. Region counts seen: europe 1,148, south_america 89. For 1.21.1, `game_versions` alone misses vanilla servers: the vanilla field alone gives 967, both together 1,200. `[VERIFIED live]`

Tags, from `GET /v2/tag/category` with `project_type = minecraft_java_server` `[VERIFIED live]`:

- features: `bosses classes custom-content dungeons economy media op personal-worlds plots pokemon pve pvp questing teams`
- gameplay: `anarchy battle-royale bedwars factions gens kitpvp lifesteal microgames minigames oneblock parkour prison racing rpg skyblock towns vanilla-like`
- meta: `adventure-mode creative-mode crossplay hardcore-mode keep-inventory network offline-mode survival-mode whitelisted world-resets`
- community: `competitive creator-community mmo recording-smp roleplay smp social technical`

Sort (`index`): `relevance`, `minecraft_java_server.verified_plays_2w`, `minecraft_java_server.ping.data.players_online`, `follows`, `date_created`, `date_modified`. `[VERIFIED live + source]` For `relevance` to rank by verified plays, the filter must contain the exact text `project_types = minecraft_java_server`. `[VERIFIED source]`

Trimmed hit `[VERIFIED live]`:

```json
{"project_id":"OgcNPs6n","slug":"aero-server","name":"Aero SMP","summary":"A no-nonsense server with just Create...",
 "project_types":["minecraft_java_server"],"categories":["neoforge","smp","social","technical"],"follows":149,"icon_url":"https://cdn.modrinth.com/...",
 "minecraft_server":{"max_players":null,"country":null,"region":"europe","languages":["en"],"active_version":null},
 "minecraft_java_server":{"address":"play.aerosmp.com",
  "content":{"kind":"modpack","version_id":"qUxSK4rP","project_id":"OgcNPs6n","project_name":"Aero SMP"},
  "ping":{"when":"2026-12-27T07:34:01Z","address":"play.aerosmp.com","data":{"version_name":"Gate 1.7.2-1.7.5-26.2","version_protocol":4,
   "description":"","players_online":19,"players_max":500}},"verified_plays_2w":3766,"verified_plays_4w":7628},
 "minecraft_bedrock_server":{"address":""},"game_versions":["1.21.1"],"mrpack_loaders":["neoforge"]}
```

A vanilla server has `"content":{"kind":"vanilla","supported_game_versions":[..],"recommended_game_version":"1.21.11"}`.

**Join flow**

- *Vanilla:* create or reuse an instance for `recommended_game_version`, then quick-play to `address`.
- *Modded:* `GET /v2/version/{content.version_id}` returns an `.mrpack` file; install it, then join. `[VERIFIED live]` Re-check `version_id` before each launch.

**Notes**

- `address` may contain a port (`host:25567`), although the model comment says it does not. `[VERIFIED live]`
- `ping.latency` is measured from Modrinth, not from the user. Never show it; ping from the client. `[VERIFIED source]`
- Tag `offline-mode` marks servers that accept unauthenticated players. Consider filtering it out by default.
- "Verified plays" are joins from the Modrinth App. `[VERIFIED docs]` Do not try to report plays from Pumice.

### 8.2 newminecraftservers.net: INTEGRATE, optional second source

- OpenAPI: <https://newminecraftservers.net/openapi.json>. Base `https://newminecraftservers.net/api/v1`, no key, CORS open. `[VERIFIED live]`
- [Terms](https://newminecraftservers.net/terms) (2026-09-18) forbid scraping and automated access "other than our documented public API within its rate limits". `[VERIFIED docs]` So API use is allowed, bulk mirroring is not ("This is not a bulk export endpoint").
- No number is published for the rate limit; 429 comes with `Retry-After: 60`. `[VERIFIED docs]` Responses send `Cache-Control: public, max-age=30`. `[VERIFIED live]`

| Endpoint | Parameters |
|---|---|
| `GET /servers` | `q` (max 160), `family` = `all\|new\|cracked`, `mode`, `edition` = `java\|bedrock`, `outcome` = `online\|offline\|unknown`, `sort` = `newest\|ranked\|relevance\|random\|votes`, `page` 1-100, `limit` 1-25 |
| `GET /servers/lookup?address=` | Exact address |
| `GET /servers/{slug}`, `/servers/{slug}/history?range=24h\|7d\|30d` | |
| `GET /minecraft-status` | Auth and session service health; useful for our status banner |

`[VERIFIED live]` for `/servers`, `/lookup` and `/minecraft-status`; `[VERIFIED docs]` for the rest.

- `mode`: `survival pvp economy vanilla smp skyblock roleplay towny anarchy factions creative kitpvp parkour lifesteal minigames bedwars prison modded rpg earth oneblock cobblemon pixelmon tycoon medieval hungergames skywars hardcore rlcraft manhunt zombie practice uhc crystalpvp buildbattle battleroyale ctf hcf`. `[VERIFIED live]`
- **No filter for country or version**; unknown parameters are a 400. `country` in results is inconsistent (`"TR"`, `"Romania"`, `"United States"`). `[VERIFIED live]`
- 10,557 Java listings, 5,834 online; survival alone is 7,220. Paging stops at page 100 x 25, so one query reaches 2,500 at most. `[VERIFIED live]`

```json
{"data":{"items":[{"id":"server_...","slug":"example","name":"Example","shortDescription":"...","country":"US",
 "classification":{"genreIds":["smp","survival"],"tags":[],"cracked":false,"crossplay":true},
 "primaryConnection":{"edition":"java","host":"play.example.com","port":25565,"latest":{"outcome":"online",
  "observedAt":"2026-12-27T07:40:00.000Z","playersOnline":42,"playersMax":500,"protocol":777,"versionName":"Paper 26.3"}},
 "availableEditions":["java"],"publishedAt":"2026-09-18T21:54:31Z","votes":{"month":10,"total":50}}],
 "page":1,"pageSize":25,"total":4276,"totalPages":172,"sort":"ranked"}}
```

(Names and numbers in this example are placeholders; the shape is real.)

Risks: a young site with one operator. Put it behind a feature switch, credit and link each listing, query only on user action, and exclude `cracked` by default.

### 8.2b Lunar Client ServerMappings: INTEGRATE

- Data: <https://github.com/LunarClient/ServerMappings>, MIT. Its documentation says: "You are free to use this data for anything you wish. As long
  as it abides by our terms of service", and offers `https://servermappings.lunarclientcdn.com/servers.json` for exactly this. `[VERIFIED docs + live]`
- One file of 750 KB with 1,512 servers, an `ETag`, and `max-age=300`. Pumice reads it again after six hours at the earliest, and only when somebody searches.
- Per server: name, addresses, game versions, regions (continents only), languages, game types, website, pictures, descriptions in many languages.
  `offline: true` means "accepts players without an account", not "down". `[VERIFIED docs]`
- **No live numbers.** Pumice pings the servers of the page that is shown, so searching here contacts those servers directly, as the multiplayer list
  of the game does. Servers that do not answer within two seconds are left out.
- It has no ranking, dates or votes: the order changes every week so that everybody gets a turn, and it takes no part in "newest" and "most popular".

**Without repeats.** The same address in any spelling is one server (case, port 25565, a dot at the end). A shared name, or addresses that differ only
in a front such as `play.` or `mc.`, are only a hint: they are joined when both lead to the same target (SRV record, then IP address and port).

### 8.3 Everything else

| Site | robots.txt | Terms | API | Verdict |
|---|---|---|---|---|
| **LabyMod server-media** ([repository](https://github.com/LabyMod/server-media)) | - | No licence, so no permission `[VERIFIED live]` | JSON files | **NOT USED** until it has one |
| **craftdex.net** | Forbids `/servers` and every `.json` for everybody `[VERIFIED live]` | A page offers JSON "for bot and tool developers" `[VERIFIED live]` | The file answered 500 `[VERIFIED live]` | **NOT USED**: the two contradict each other. Worth asking |
| **findmcserver.com** (Mojang + GamerSafer) | Cloudflare content-signal text, no rules `[VERIFIED live]` | "Own non-commercial purposes"; no obtaining information "using any method not expressly permitted by GamerSafer" ([terms](https://findmcserver.com/terms-of-service)) `[VERIFIED docs]` | None documented. The site has internal JSON routes, which are not permission `[VERIFIED live]` | **LINK-OUT ONLY**. Best partner to ask: Mojang-reviewed badges, languages, locations. Contact: <https://findmcserver.com/contact> |
| **topg.org** | Disallows `/search`, `/dashboard` and similar `[VERIFIED live]` | No bulk copying through the connector ([terms](https://topg.org/tos), 2026-12-24) `[VERIFIED docs]` | Public MCP at `https://topg.org/mcp/public`, tool `search_servers` with `query, game, tag, country, online_only, sort, limit` (max 25) `[VERIFIED live]`. Meant for AI apps `[VERIFIED docs]` | **LINK-OUT ONLY**. Good filters, so ask permission for launcher use |
| **minecraft-mp.com** | Disallows `/search/`, `/embed/` `[VERIFIED live]` | Silent on scraping `[VERIFIED docs]` | [API](https://minecraft-mp.com/help/api/) needs a per-server key: votes, voters, own details. No listing `[VERIFIED docs]` | **LINK-OUT ONLY** (country, version and type pages) |
| **minecraftservers.org** | Disallows `/search` `[VERIFIED live]` | Copies for personal use only ([terms](https://minecraftservers.org/terms)) `[VERIFIED docs]` | None; `/api` is a 404 `[VERIFIED live]` | **LINK-OUT ONLY** |
| **minecraft-server.net** | - | - | Redirects to minecraftservers.org `[VERIFIED live]` | **SKIP** |
| **minecraft-server-list.com** | Disallows `/servers/`, `/searcher/`, `/tools/api/` `[VERIFIED live]` | "Not allowed to use any kinds of scripts or macros to communicate with this site" ([terms](https://minecraft-server-list.com/terms-of-use/)) `[VERIFIED docs]` | None found | **LINK-OUT ONLY** |
| **Planet Minecraft servers** | 403 challenge `[VERIFIED live]` | Not readable `[UNVERIFIED]` | None found `[UNVERIFIED]` | **NOT USED** |
| **minecraftserver.buzz** | Disallows `/api/`, `/search` `[VERIFIED live]` | No scraping at scale without written permission `[VERIFIED docs]` | `api.minecraftserver.buzz` returns 401 `[VERIFIED live]` | **LINK-OUT ONLY** |
| **mclist.io** | Allows all; `search=yes` content signal `[VERIFIED live]` | No terms page found `[VERIFIED live]` | None found `[VERIFIED live]` | **LINK-OUT ONLY** |
| **minecraft-statistic.net** | Disallows `/api/` `[VERIFIED live]` | - | "API access is currently disabled" since 2026-07-29 ([page](https://minecraft-statistic.net/en/api_description.html)) `[VERIFIED docs]` | **SKIP** |

### 8.4 Status services (not lists)

| Service | Endpoint | Limits |
|---|---|---|
| mcsrvstat.us | `GET https://api.mcsrvstat.us/3/{address}`, Bedrock `/bedrock/3/{address}` | Cached 5 minutes. Non-empty descriptive `User-Agent` required, else 403 `[VERIFIED live + docs]` |
| mcstatus.io | `GET https://api.mcstatus.io/v2/status/java/{address}?timeout=5.0` | 5 req/s per IP, 1 minute cache `[VERIFIED live + docs]` |

Verdict: SKIP by default. Our own ping is faster, gives the user's real latency, and does not tell a third party which servers the user plays on. A manual "Check from outside" button could use one of them. Never send them an address with `?` properties or `id@` (section 9.4).

---

## 9. In-house ping and `servers.dat`

Sources: [Server List Ping](https://minecraft.wiki/w/Java_Edition_protocol/Server_List_Ping), [servers.dat format](https://minecraft.wiki/w/Servers.dat_format), [26.4 Snapshot 1 notes](https://www.minecraft.net/en-us/article/minecraft-26-4-snapshot-1), and the 26.4.1 client (class files are no longer obfuscated). I pinged four public servers with a client written from scratch.

### 9.1 Modern ping (1.7+)

All `[VERIFIED live]` unless noted.

1. Resolve the address (9.3) and open TCP.
2. Every packet is `VarInt length` + `VarInt packetId` + data. VarInt: 7 bits per byte, least significant group first, high bit = more bytes, max 5 bytes. String: VarInt byte length + UTF-8. Other numbers are big-endian.
3. Send **Handshake** `0x00`: VarInt protocol version, String host, u16 port, VarInt next state = `1`.
4. Send **Status Request** `0x00` with no data (both can go in one write).
5. Read **Status Response** `0x00`: one String with JSON.
6. Optional latency: send **Ping** `0x01` with an i64, read **Pong** `0x01` with the same i64. Time only this step.

```json
{"version":{"name":"Velocity 1.7.2-26.4.1","protocol":779},"players":{"online":13809,"max":60000,"sample":[{"name":"...","id":"..."}]},
 "description":{"text":"DonutSMP.net ","color":"#00A6FF","extra":["\n",{"text":"...","color":"white"}]},
 "favicon":"data:image/png;base64,iVBORw0...","enforcesSecureChat":false}
```

Parsing rules:

- Every top-level field is optional and lenient in vanilla: a bad `players` must not fail the whole status. `[VERIFIED source]`
- `description` is a plain string with `§` codes, **or** a text component. `extra` can contain bare strings. Hex colours occur. `[VERIFIED live]`
- `favicon`: strip the `data:image/png;base64,` prefix and any `\n`. Vanilla still strips newlines, contrary to the wiki. `[VERIFIED source]` Vanilla draws only 64x64 icons. `[VERIFIED source]` Limit size before decoding.
- `contact` (string) is new in 26.4, from `status-contact-details`. `[VERIFIED docs + source]`
- Modded hints: old Forge adds `modinfo` `[VERIFIED live]`; newer Forge uses `forgeData` `[UNVERIFIED]`.
- `sample` can be empty, or used for advertising text. `online` may exceed `max` (2b2t: 1,169 / 1). `[VERIFIED live]`
- **Protocol number:** `-1` works for a ping, but some proxies echo it back (2b2t returned `protocol: -1`). Send the protocol of the instance the user will play, so the compatibility check is right. Read it from `version.json` in the client jar: `protocol_version` is 779 for 26.4.1. `[VERIFIED live]`
- The JSON sample on the wiki page is currently wrong: it shows a status website's wrapper (`online`, `kind`, `raw`). Use the shape above. `[VERIFIED live]`
- Suggested limits (our choice): connect 3 s, total 5 s, max packet 2 MiB, 16-32 pings at once, results cached 60 s.

### 9.2 Legacy ping (1.6 and older)

- Client sends `FE 01 FA`, then u16 `11` and `MC|PingHost` in UTF-16BE, u16 `7 + hostBytes`, u8 protocol (vanilla 26.4.1 sends 127), u16 host length in UTF-16 units, host in UTF-16BE, i32 port. For 1.4-1.5 only `FE 01`; for Beta 1.8-1.3 only `FE`. `[VERIFIED docs]`, 127 `[VERIFIED source]`
- Server answers `FF`, u16 length in UTF-16 units, then UTF-16BE `§1\0protocol\0version\0motd\0online\0max`. `[VERIFIED live]` on CubeCraft. Protocol is always 127 from 1.7+ servers.
- Beta-1.3 answer: `motd§online§max` with no `§1` header. `[VERIFIED docs]`
- Vanilla tries it only after the modern ping fails. `[VERIFIED source]` Three of four big servers closed the connection without answering `[VERIFIED live]`, and 26.4 servers can turn it off with `enable-legacy-status`. `[VERIFIED docs]` Use it only as a fallback for old-version instances.

### 9.3 Address and SRV rules

As in vanilla 26.4.1 `[VERIFIED source]`:

- Default port 25565. IPv6 with a port needs brackets.
- Look up `_minecraft._tcp.{host}` SRV **only when the port is 25565**, even if the user typed `:25565`.
- Take the **first** record returned; priority and weight are ignored. No record or an error: use the original host.
- Then resolve A/AAAA for the target.

### 9.4 New in 26.4: properties in addresses

`[VERIFIED docs + source]`

- An address may be `host[:port]?key=value&key2`, percent-encoded, and `id@host` means `host?_id=id`. Keys starting with `_` are reserved for vanilla.
- The handshake host is now up to 1,024 characters. With an SRV redirect it is `{resolved}?_o={original}:{originalPort}`, and the port is the resolved one. Before 26.4, vanilla was inconsistent (bug MC-278651).
- For our ping, sending the original host name worked on all three SRV servers tested. `[VERIFIED live]` Matching vanilla exactly is safer for proxies that route by host.
- `allowed-connection-ids` in `server.properties` makes a server ignore pings and logins without a matching `_id`. So "no answer" may mean "you need an id".
- **Do not treat an address as a bare host string.** Parse and keep the properties, in `servers.dat` too. `_id` works like an invite code: hide it in logs, screenshots, exports and third-party requests. It is sent unencrypted.

### 9.5 `servers.dat`

- Location: the instance's game directory. **Uncompressed** NBT, unlike most NBT files. A real file starts with `0A 00 00 09 00 07 "servers" 0A <i32 count>`. `[VERIFIED live + source]`

```text
root compound (empty name)
  servers: list<compound>
    name: string            ip: string (may include port, "?props" or "id@")
    icon: string            base64 PNG WITHOUT the "data:image/png;base64," prefix; optional
    acceptTextures: byte    1 = accept server packs, 0 = never, absent = ask
    hidden: byte            1 = not shown (Direct Connect history); vanilla keeps at most 16
    acceptedCodeOfConduct: int   Java String.hashCode() of the accepted text; since 1.21.9; optional
```

`[VERIFIED source]` for names and types; `absent = ask` is inferred from the `prompt` state. `[UNVERIFIED]`

- Vanilla writes a temp file, keeps `servers.dat_old`, then swaps. `[VERIFIED source]` Do the same.
- Preserve unknown tags, and strings are Java Modified UTF-8. `[UNVERIFIED]` here, standard NBT behaviour.
- The game keeps the list in memory and writes the whole file on save, so do not edit it while that instance is running. Apply changes after exit. `[UNVERIFIED]` inference from the load/save code.
- LAN games: UDP multicast `224.0.2.60:4445`, text `[MOTD]..[/MOTD][AD]port[/AD]`, every 1.5 s. `[VERIFIED docs]`

---

## 10. Open items

1. Ask Overwolf for an agreement that fits an open-source launcher, so that Pumice does not have to depend on the mirror (2.4).
2. Ask Modrinth whether v3 server search may be used by a third-party launcher until those fields reach v2.
3. Ask GamerSafer (findmcserver.com) and TopG for permission to use their listing data.
4. Publish the repository, then put its URL in the `User-Agent` (PaperMC requires a contact).
5. Re-test the CurseForge CDN for 401 before release.
6. Retry the CurseForge calls on the official host once somebody has a key; everything here was seen through the mirror.

---

## 11. Skins

Checked on 2026-12-27 with real requests. Only sites with a public API meant for other programs take part.

| Site | What it offers | Terms | Verdict |
|---|---|---|---|
| **Photo2Skin** | `GET https://app.photo2skin.com/api/library/skins?sort=&tag=&q=&page=`, 60 a page, 5,877 skins; picture at `/library/skins/{id}/skin.png` `[VERIFIED live]` | [Developers](https://app.photo2skin.com/developers): "Read-only and free", no account, "keep it under a request a second and cache what you can", link to the page of the skin `[VERIFIED docs]` | **USED**. Popular, newest, search, tags. Up to a quarter of a page are HD skins, which the game refuses: left out |
| **MC Skins Free** | `GET https://mcskinsfree.com/api/skins?sort=&tag=&q=&sd=1&cursor=`, [schema](https://mcskinsfree.com/api/openapi.json); 129 skins of 64x64; pictures on `static.mcskinsfree.com` `[VERIFIED live]` | The schema calls it "the public JSON API", 120 requests a minute without an account. "Every published skin is free to download and to play with" ([terms](https://mcskinsfree.com/en/terms)). robots.txt keeps crawlers out of `/api/`; Pumice only asks when a person looks `[VERIFIED docs]` | **USED** |
| **MineSkin** | `GET https://api.mineskin.org/v2/skins?size=&filter=&after=`; pictures on `textures.minecraft.net` `[VERIFIED live]` | "Other users can load and use public skins through MineSkin and its API" ([terms](https://mineskin.org/legal/terms)) `[VERIFIED docs]` | **USED for search and themes**. Its plain list is what programs of servers upload, and one naked skin was among 32 of them. Pumice looks at each picture and drops heads without a body, test cards and bare bodies |
| **Mojang** | Name to UUID to skin, see accounts-and-services.md | - | **USED** for the skin of a player by name |
| Mineatar, MCCatalog, Crafatar and similar | Pictures of a player by name or UUID. Their galleries are not part of the API `[VERIFIED docs]` | - | **NOT USED**: Mojang answers the same question |
| NameMC, The Skindex, Planet Minecraft | Cloudflare challenge (403) for programs `[VERIFIED live]` | - | **NOT USED** |
| NovaSkin, needcoolshoes, minecraftskins.net, mcskins.top, skinsmc.org, laby.net | Web pages only; no API found `[VERIFIED live]` | No permission found for other programs | **NOT USED** |
| skins.9minecraft.net | 38,051 skins as web pages, no API `[VERIFIED live]` | robots.txt allows all, but no terms and no word on where the skins come from | **NOT USED** |
| Hugging Face sets with 1 and 20 million skins | Rows over an API `[VERIFIED live]` | Licence "other", collected without asking the authors | **NOT USED** |

None of them marks adult content; they remove it. Pumice also leaves out names and tags with such words.
