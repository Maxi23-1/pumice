<h1 align="center"><img src="docs/images/logo.png" width="480" alt="Pumice"></h1>
<p align="center"><b>A free, open-source launcher for Minecraft: Java Edition.<br>Built to be fast, calm, and to never lose anything of yours.</b></p>
<p align="center">
<a href="https://github.com/Maxi23-1/pumice/releases/latest"><b>Download</b></a> for Windows, macOS and Linux ·
<a href="docs/install.md">Install guide</a> ·
<a href="docs/comparison.md">Comparison</a> ·
<a href="docs/performance.md">Benchmarks</a> ·
<a href="docs/cli.md">Command line</a>
</p>
<p align="center">
<a href="https://github.com/Maxi23-1/pumice/actions/workflows/ci.yml"><img src="https://github.com/Maxi23-1/pumice/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

![The home page of Pumice](docs/images/home.webp)

No ads. No telemetry. No account with us. Your games, worlds and settings stay in plain folders on your computer.

> **Version 0.2 is young.** What was tested, what was not, and what is missing is written down honestly in
> [docs/status.md](docs/status.md). Keep backups of worlds you love; Pumice makes that easy.

## Only in Pumice

Most launchers can install mods. Few help when something goes wrong, and almost none let you touch what is inside. We searched the source of 18
open launchers for everything in this part and did not find it; the [comparison](docs/comparison.md) says exactly what was checked, and what
others do better.

### Know before you press Play

| | |
|---|---|
| ![Mods that will not get along](docs/images/compat.webp) | **Which mods will not get along.** Pumice reads the code inside your mods, without starting the game, and says which ones will crash or break each other: missing pieces, methods that no longer exist, two mods that rewrite the same spot. Each warning says how sure it is and what to do. |
| **What will I lose?** Before a mod goes away, Pumice looks inside your worlds and tells you where its blocks, items and creatures are, and how many chunks they touch. | ![World impact](docs/images/impact.webp) |
| ![Lab](docs/images/lab.webp) | **Does it really run faster?** The lab plays two setups of the same instance in turns and tells you the difference, with its uncertainty. No more placebo tweaks. |

### Undo anything

| | |
|---|---|
| ![Timeline](docs/images/timeline.webp) | **A timeline for every instance.** Each change is recorded: mods, configs, options, loader. Go back, compare two moments, try something on a branch, or start a new instance from last Tuesday. Files are shared, so it costs almost no space. |
| **It worked yesterday.** Pumice walks the timeline for you, starts test copies of the game, and names the change that broke it, even when it was a line in a config file. | ![Crash explanation](docs/images/crash.webp) |

### Open your worlds and change them

![A world](docs/images/world.webp)

* **A map in the launcher**, of every dimension, without opening the game.
* **Players:** what they carry, slot by slot, health, hunger, experience and position. Move an item, repair it, give yourself back what a bug took.
* **Rules, difficulty, game mode, cheats, hardcore, time and weather**, also when the world never had cheats.
* **A full NBT editor** for `level.dat`, players and chunks: a tree with search, a backup before each save, and undo.
* **Data packs** on, off and in order. **Damaged worlds** checked and repaired. **Unvisited chunks** removed to shrink a world or let new biomes appear.

| | |
|---|---|
| ![Editing a player](docs/images/player.webp) | ![NBT editor](docs/images/nbt.webp) |

### Make one out of many

| | |
|---|---|
| ![Merging resource packs](docs/images/merge.webp) | **Merge resource packs.** See every conflict side by side and choose the winner for each texture. The result is a normal pack you can share. Right click in an instance does it in one step. |
| **Settings that follow you.** Change a key, the volume or your server list in one instance, and all the others have it, also those you make later, even between Minecraft 1.12 and today. You choose what is shared. | ![Shared settings](docs/images/sync.webp) |

### Your own server, without knowing how

![Your own server](docs/images/hosting.webp)

Pick the kind of server from a list with every version and build, or turn an instance or a world into one: mods that only work on your side are left
out by themselves. Then a live console with suggestions, players, plugins, backups while it runs, and an explanation in plain words when it crashes.
Friends join with an address that needs no account and no router settings.

## Everything else you would expect

**Play.** Every Java version of Minecraft from the first alphas to today's snapshots, with Fabric, Forge, NeoForge, Quilt and
OptiFine, and the **Rust Edition**: [Horizon](docs/status.md), the game rebuilt in Rust by another project, with its own mods. The right Java
downloads itself. Memory and Java options follow your computer and your mods, and each choice says why.

**Find.** Modrinth, CurseForge, SpigotMC and Hangar in one search, without any key or account. A project that is in several stores appears
once, and you choose where it comes from. Filters you can save: loader, version, tags, licence, size, age, popularity, shader
performance, "works alone", "needs Create". Everything a mod needs comes with it, and what cannot
work together is said before it is installed.

![Discover](docs/images/discover.webp)

**Make it yours.** Icons, landscapes or your own photos for every instance. Pick the main colour and one of two styles, the calm one or *Blocks*,
made of pixels. Move the bar, choose what is on each page, or write a theme in plain CSS and share it.

| Classic | Blocks |
|---|---|
| ![Classic, light](docs/images/home-light.webp) | ![Blocks](docs/images/home-blocks.webp) |

**Move in.** Bring your instances from the Modrinth App, Prism, MultiMC, CurseForge, ATLauncher, GDLauncher and the official
launcher. They are copied, never changed, and the import can be undone.

**Share.** A code that fits in a chat message, a file for Modrinth or CurseForge launchers, or "follow me", so friends stay in sync
with your pack. You choose what goes in, and Pumice warns about private things.

**Join servers.** Your server lists in one place, and thousands of public servers from several directories in one list, without repeats.

**Make texture packs.** Paint blocks, items and creatures and see them in 3D while you do, change texts and sounds, and put the pack into an instance
with one click. The pictures come from your own copy of the game.

**Skins and screenshots.** A 3D wardrobe with both skin layers and a pixel editor, thousands of skins from three galleries to try on, and a gallery
that knows where and when each picture was taken.

![Wardrobe](docs/images/wardrobe.webp)

**See your story.** When you play, where, and whether the game got slower after that one mod.

**Plugins** in JavaScript that can only do what you allowed, one permission at a time. **A command line** for everything, with JSON and stable exit
codes, and an MCP server so that AI assistants can manage instances. They cannot delete anything or run programs unless you say so.

```console
$ pumice instance create "Skyblock" --version 1.21.1 --loader fabric
$ pumice add skyblock sodium iris lithium
$ pumice launch skyblock
```

## Performance

Speed is a feature, so it is measured, not claimed. The numbers, the computer they come from, the method and the commands to repeat them are
in [docs/performance.md](docs/performance.md).

<!-- performance:start -->
| | |
|---|---|
| The first page, complete with your instances | 0.43 s after you start Pumice |
| Memory while idle, web view included | 95 MB. The Modrinth App needs 550 MB, its ads included |
| Switch to another instance | 12 ms |
| Install a second instance of the same version | 0.2 s |
| From *Play* until Java starts | 0.03 s |

Two launchers with a native interface are lighter still: the window of Prism Launcher is there after 0.15 s and that of Pandora after 0.3 s, with 13 and 30 MB. We chose the
web view for its themes, animations and page design, and keep it as small as we can.

![Memory while idle, all processes](docs/images/bench-memory.svg)
<!-- performance:end -->

How it stays light: one Rust process and the web view your system already has; nothing runs at start that the first page does not
need; while you play, the window is thrown away and its memory with it.

## Get started

1. [Download](https://github.com/Maxi23-1/pumice/releases/latest) and install it, or take the [portable copy](docs/install.md#portable)
   that needs no installation. Windows and macOS show a warning, because the app is not
   signed with a paid certificate yet: [what to do](docs/install.md).
2. Choose your colour and style.
3. Add your account. *Sign in with Microsoft needs an application id that Microsoft has to approve first; see
   [docs/microsoft-login.md](docs/microsoft-login.md) for the current state.*
4. Press **New instance**, or bring your old ones.

## Documentation

| | |
|---|---|
| [Install](docs/install.md) | Every system, warnings, portable use, building it yourself |
| [Status](docs/status.md) | What is finished, untested or missing |
| [Command line](docs/cli.md) | Commands, JSON, exit codes, MCP |
| [Themes](sdk/plugin/THEMES.md) | The safe theme interface, with examples |
| [Plugins](sdk/plugin/README.md) | Tutorial, API, permissions, publishing |
| [Architecture](ARCHITECTURE.md) | How it is built and why |
| [Comparison](docs/comparison.md) · [Performance](docs/performance.md) | With sources and methods |
| [Legal notes](docs/legal.md) · [Third-party software](docs/third-party.md) | |

## Contributing

Bug reports, translations, themes and code are welcome: [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[GPL-3.0-or-later](LICENSE); the plugin SDK in `sdk/` is MIT.

You need to own Minecraft: Java Edition. **Pumice is not an official Minecraft product. It is not approved by or associated with Mojang or
Microsoft.** Nothing of Mojang's is included in this repository or in the downloads.
