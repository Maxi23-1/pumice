<p align="center"><img src="docs/images/logo.png" width="96" alt=""></p>
<h1 align="center">Pumice</h1>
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

> **Version 0.1 is young.** What was tested, what was not, and what is missing is written down honestly in
> [docs/status.md](docs/status.md). Keep backups of worlds you love; Pumice makes that easy.

## Why another launcher

Most launchers can install mods. Few help when something goes wrong. Pumice is built around one idea: **every change can be
undone, and every problem explained**.

| | |
|---|---|
| ![Timeline](docs/images/timeline.webp) | **A timeline for every instance.** Each change is recorded with what changed: mods, configs, options, loader. Go back, compare two moments, or start a new instance from last Tuesday. Files are shared, so it costs almost no space. |
| **It worked yesterday.** Pumice walks the timeline for you, asks "does it work?" a few times, and names the change that broke the game, even when it was a config file. | ![Crash explanation](docs/images/crash.webp) |
| ![World impact](docs/images/impact.webp) | **What will I lose?** Before a mod goes away, Pumice looks inside your worlds and tells you where its blocks are and how many chunks they touch. |
| **One pack out of many.** Merge resource packs, see every conflict side by side, and choose the winner for each texture. The result is a normal pack you can share. | ![Merging resource packs](docs/images/merge.webp) |
| ![Lab](docs/images/lab.webp) | **Does it really run faster?** The lab runs two setups of the same instance in turns and tells you the difference, with its uncertainty. No more placebo tweaks. |

We searched the source of 18 open launchers and found none of these five there; the [comparison](docs/comparison.md) says exactly
what was checked, and what others do better.

## Everything else you would expect

**Play.** Every Java version of Minecraft from the first alphas to today's snapshots, with Fabric, Forge, NeoForge, Quilt and
OptiFine. The right Java downloads itself. Memory and Java options follow your computer and your mods, and each choice says why.
Also Rust Edition, the unofficial rewrite by the Horizon project, with its own versions and its own catalogue of mods.

**Find.** Modrinth, CurseForge and Hangar in one search, with filters you can save: loader, version, tags, licence, size, age,
popularity, shader performance, "works alone", "needs Create". Everything a mod needs comes with it, and what cannot work together
is said before it is installed.

![Discover](docs/images/discover.webp)

**Move in.** Bring your instances from the Modrinth App, Prism, MultiMC, CurseForge, ATLauncher, GDLauncher and the official
launcher. They are copied, never changed, and the import can be undone.

**Share.** A code that fits in a chat message, a file for Modrinth or CurseForge launchers, or "follow me", so friends stay in sync
with your pack. You choose what goes in, and Pumice warns about private things.

**Worlds.** Backups, a map, players, game rules, data packs, repair, a real NBT editor with undo.

![A world](docs/images/world.webp)

**Servers.** Your server lists in one place, a directory with filters, and your own server in a few clicks: Paper, Fabric, Forge
and more, with plugins, backups and a console. Friends join through playit.gg, bore or your router.

![Your own server](docs/images/hosting.webp)

**Skins and screenshots.** A 3D wardrobe with both skin layers, and a gallery that knows where and when each picture was taken.

![Wardrobe](docs/images/wardrobe.webp)

**Yours to change.** Pick the main colour and one of two styles, the calm one or *Blocks*, made of pixels. Move the bar, choose what is
on each page, or write a theme in plain CSS and share it.

| Classic | Blocks |
|---|---|
| ![Classic, light](docs/images/home-light.webp) | ![Blocks](docs/images/home-blocks.webp) |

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

1. [Download](https://github.com/Maxi23-1/pumice/releases/latest) and install it. Windows and macOS show a warning, because the app is not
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
