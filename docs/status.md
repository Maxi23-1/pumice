# Status of version 0.1

Written on 27 December 2026. This page says plainly what works, what nobody has tried yet, and what is missing. If your
experience differs, please open an issue.

**Tested** means that somebody ran it for real, on the computer described in [performance.md](performance.md) (Windows 11,
x64), not only that there are automated tests. Automated tests run on Windows, Linux and macOS for every change.

## Tested for real

<!-- tested:start -->
<!-- tested:end -->

## Built, but not tested for real

| What | Why |
|---|---|
| Sign in with Microsoft, official skins and capes, online play with a Microsoft account | Microsoft has to approve the application id of a new launcher first. The code follows the published flow and is tested against a local copy of the servers. See [microsoft-login.md](microsoft-login.md) |
| CurseForge search, downloads and updates | Needs an API key that belongs to the project. Written against the documentation and tested with recorded answers |
| Tunnels: playit.gg with an account, bore against its public server, opening the port of a router | They open the computer to the internet, so they were not tried unattended |
| macOS and Linux beyond the automated tests: installers, the web view, keychains, tray | No such computer was at hand |
| Windows on ARM | Built and unit tested by GitHub only |
| Imports from Prism, MultiMC, CurseForge, ATLauncher, GDLauncher and others | Those launchers were not installed. The importers follow their documented formats and are tested with files made after them |
| Spigot servers (built with BuildTools), and Forge, Quilt, Purpur and Folia servers | Only Paper, Fabric and NeoForge servers were started |
| Opening an export of Pumice in other launchers | Checked against the format descriptions only |

## Known limits

* **Frame rates need Minecraft 1.21.11 or newer.** Older versions do not report them, so the lab compares only start-up time and memory there.
* **Start-up time per mod is an estimate**, read from the pauses between lines of the log. Pumice says so where it shows it.
* **The world impact check knows blocks, block entities, entities and items in player inventories and containers it can read.** Data that a mod
  keeps in its own files is not counted.
* **With three runs per side, the lab finds about six in ten real differences of 20 %.** More runs find more. It rarely claims a difference that is not there.
* **Horizon is experimental**: it is a rewrite of the game by another project, plays one version and runs no mods.
* Texts are complete in the languages listed in the settings; several were translated without a native speaker checking them.
* The app is not signed or notarised, so Windows and macOS warn on the first start.

## Left out on purpose

| What | Why |
|---|---|
| Bedrock Edition | There is no official way for a third party to install or start it. The known ways depend on extracting packages from the Microsoft Store or on emulation, which breaks when Microsoft changes something, and the terms do not allow it |
| Downloads from Planet Minecraft, ShaderLabs and SpigotMC | They have no public interface or forbid automated access. Pumice opens their pages in the browser |
| Control of Aternos servers | Their terms forbid automated access. Pumice links to them |
| Mods or overlays of our own inside the game | Pumice never changes the game |
| Linked worlds between two launchers | Two programs writing one world can damage it. Worlds are copied |
| Telemetry | None |
