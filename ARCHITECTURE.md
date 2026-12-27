# Architecture

Pumice is a native Rust core with a thin web interface on top. This page explains how the parts fit
and why they were chosen. The rules for contributors are in [docs/dev/contract.md](docs/dev/contract.md)
and [docs/dev/ui-guide.md](docs/dev/ui-guide.md).

## The shape

```
  desktop window          command line          AI assistants         plugins
  SolidJS + Tauri         pumice                 pumice mcp            QuickJS
        │                     │                      │                    │
        └──────────────┬──────┴──────────────┬───────┘                    │
                       ▼                     ▼                            ▼
               ┌──────────────────────────────────────────────────────────────┐
               │  Method registry: name, permission, JSON Schema, handler     │
               └──────────────────────────────────────────────────────────────┘
                       │
   ┌────────┬──────────┼─────────┬─────────┬──────────┬─────────┬─────────┬──────────┐
   ▼        ▼          ▼         ▼         ▼          ▼         ▼         ▼          ▼
 game    accounts   content    packs    history    worlds    hosting   insight    respack
   └────────┴──────────┴─────────┴────┬────┴──────────┴─────────┴─────────┴──────────┘
                                      ▼
              base: settings, events, tasks, downloads, cache, object store, instances
```

| Folder | What it is |
| --- | --- |
| `crates/pumice-base` | Shared services. No feature lives here. |
| `crates/pumice-game` | Versions, Java, loaders, installing, launching, tuning, Horizon. |
| `crates/pumice-accounts` | Microsoft and offline accounts, keychain, skins. |
| `crates/pumice-content` | Modrinth, CurseForge, Hangar; installing, dependencies, updates, mixin map. |
| `crates/pumice-packs` | Modpacks, export, share codes, importers. |
| `crates/pumice-history` | Timeline with branches, settings sync, A/B lab. |
| `crates/pumice-worlds` | NBT, worlds, data packs, servers, screenshots, world impact scan. |
| `crates/pumice-hosting` | Local servers and tunnels. |
| `crates/pumice-insight` | Crash diagnosis, statistics, recordings, mod bisection. |
| `crates/pumice-respack` | Resource pack merging. |
| `crates/pumice-extend` | Themes and plugins. |
| `crates/pumice-core` | Puts the crates together. Front ends depend on this one only. |
| `crates/pumice-cli` | `pumice`: commands, MCP server, HTTP bridge. |
| `crates/pumice-bench` | Benchmarks. Not shipped. |
| `apps/desktop` | The interface and its Tauri shell. |
| `sdk/plugin` | Types and guides for plugin and theme authors (MIT). |

## One registry instead of four APIs

Everything a person can do is a **method** such as `content.install`. A method has a name, one
parameter type, one result type, a permission and a sentence of documentation. The window, the command
line, the MCP server and plugins all call the same methods through the same dispatcher.

* TypeScript types, MCP tools, `pumice api describe` and the plugin types come from the Rust types.
  They cannot drift.
* A permission is checked in one place. A plugin that asks for `worlds.backup` without `worlds:write`
  is refused by the same code whatever way it tries.
* Every feature works without a window. That is why the command line is complete from the first day.

Work that takes longer than about 300 ms is a **task**: the method answers at once with an id, and
progress arrives as events. Tasks can be cancelled and leave nothing half done.

## Why it is light

**Hibernation.** A launcher is useless while you play, but its window keeps hundreds of megabytes. When
the game is up, Pumice destroys its webview. A small native process stays to count play time and catch
crashes, and the window returns when the game ends. You can choose to keep it instead.

**Nothing at start-up.** Opening the core reads one settings file. The database opens on the first
query, the HTTP client on the first request, every page is loaded when it is first visited, and plugins
start when something needs them. A test fails when a crate does work in its `init`.

**One copy of each file.** Mods, packs and snapshots live in a store named by their hash. Instances get a
copy-on-write clone where the file system has them, a hard link otherwise, a plain copy as a last resort.
Files that players edit are never hard-linked.

**Raw results.** The core serialises an answer once and the window receives that text as it is. Events are
sent in batches, at most one batch per frame.

**A small interface.** SolidJS updates the exact node that changed. There is no component library, no
CSS framework and no 3D engine: the kit, the charts and the skin viewer are a few kilobytes each.

## Why these technologies

| Choice | Reason | What was given up |
| --- | --- | --- |
| Rust | Predictable memory, real threads for hashing and unpacking, one binary | Slower builds |
| Tauri 2 | Uses the web view of the system: a 10 to 20 MB installer instead of 100+ | Three engines to test (WebView2, WKWebView, WebKitGTK) |
| SolidJS | Smallest and fastest of the reactive libraries with a normal component model | Fewer ready-made parts |
| SQLite | One file, safe across crashes, needed for statistics anyway | A C dependency |
| QuickJS for plugins | 330 KB per plugin, starts in 2 ms, no access to anything by default | No npm packages without bundling |

A purely native interface (egui, iced, GPUI) would use less memory while open. It was rejected because
themes, right-to-left text, accessibility and input methods are much better in a web view, and because
hibernation removes the cost at the moment when it matters.

## Safety

* **Accounts.** Tokens are encrypted with a key kept in the system keychain. They never appear in any
  method, event or log, and a test launches a full sign-in while capturing every log line to prove it.
* **Untrusted files.** Archives and packs are read by one module that refuses absolute paths, `..`, links and
  zip bombs. Deletions go to the system trash.
* **Before every change** to an instance the timeline takes a snapshot, so that nothing you do in Pumice is final.
* **Plugins** are separated by the permission check of the registry and by an engine that has no file, network
  or process access of its own. The permissions are the security boundary: you approve them one by one, and
  the core enforces them on every call. The sandbox is only the second wall.
* **Themes** can restyle everything except the dialogs that ask for permissions or passwords, which are
  mounted out of reach.
* **The window** has a strict content policy: no remote scripts, no frames, and images only through the core.

## Data on disk

| Path | Contents |
| --- | --- |
| `settings.json` | All settings. A broken file is set aside, never deleted. |
| `pumice.db` | Statistics, caches, indexes. Can be deleted without losing instances. |
| `instances/<id>/instance.json` | What an instance is. Readable and portable. |
| `instances/<id>/content.json` | What is installed, with hashes and origins. |
| `instances/<id>/minecraft/` | The game folder. |
| `instances/<id>/timeline/` | Snapshots, as small lists of hashes. |
| `store/` | Files by hash. |
| `meta/`, `java/` | Official game files and Java runtimes. |

The default place is `%APPDATA%\Pumice`, `~/Library/Application Support/Pumice` or `~/.local/share/pumice`. A file named
`pumice-portable` next to the program keeps everything beside it instead.

## Tests

Unit tests sit next to the code and need no network. Tests named `live_*` talk to real services and run on
demand. `scripts/smoke.sh` installs a real version on a clean machine in CI and checks the launch command on
Windows, macOS and Linux. Benchmarks and their method are in [docs/performance.md](docs/performance.md).
