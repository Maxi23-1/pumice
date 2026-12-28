# Status of version 0.2

Written on 27 December 2026. This page says plainly what works, what nobody has tried yet, and what is missing. If your
experience differs, please open an issue.

**Tested** means that somebody ran it for real, on the computer described in [performance.md](performance.md) (Windows 11,
x64, and Ubuntu 24.04 inside it), not only that there are automated tests. Automated tests run on Windows, Linux and macOS for every change.

## Tested for real

<!-- tested:start -->
| What | Result |
|---|---|
| Vanilla 26.4.1, 1.8.9, 1.5.2 and Beta 1.7.3 | Installed from nothing and started to the main menu, confirmed with a picture. 1.17.1, Classic 0.0.11a and rd-132211 are confirmed by their log only, Alpha 1.2.6 by its menu and draw loop |
| Fabric 26.4.1, NeoForge 1.21.1, Forge 1.20.1, 1.12.2 and 1.7.10 | The same, with a picture of the menu. Quilt 26.4.1 by its log |
| Java 8, 17, 21 and 25 | Downloaded, verified and used by the versions above. The presets were accepted by Java 8, 17, 21, 22 and 25 |
| The app itself, on Windows | First start with every step of the welcome, in Spanish and English; a world opened with one click in Fabric 26.4.1 with Sodium, Iris and six more; the window went away while the game ran, and came back to the same page when it closed |
| Installing and updating on Windows | The published installer of 0.1.0, the update to 0.1.1 from inside the app (ten seconds, signature checked, opened again by itself), and the uninstaller |
| The portable copy for Windows | Unpacked, opened, renamed and updated from inside the app with a signed test release. The data and the name stayed, and nothing was written outside its folder |
| Quitting in the middle of work | The window was closed while a modpack with 48 files was being installed. The installation finished, and then the app ended |
| Linux | On Ubuntu 24.04 inside Windows (WSL): the command line tool installed Minecraft 1.21.1 with Fabric, Java and Sodium and started it. The AppImage opened with its welcome page, and the game started from inside it saw nothing of the AppImage |
| Import from the Modrinth App | Two instances, one with 178 mods and 1.2 GB. The originals were identical afterwards, checked by a hash of every name, size and date |
| The lab | Six runs of the real game in five minutes: 1,834 frames per second with Sodium and 1,232 without. With two runs per side it said, rightly, that this is too few to be sure |
| Compatibility check | Four modpacks from Modrinth with 43 to 150 mods, of which none was said to crash, and 22 combinations that do not fit, of which all were found. Its fixes were tried on three of them and worked. The numbers and how they were made are in [compatibility.md](compatibility.md). What it says was compared with the version demands of the authors, not with a start of the game |
| The search for a bad change | Four mods were added one by one to a working instance, one of them without the mod it needs. The launcher started and closed the real game twice and named the right one after 32 seconds |
| Rust Edition (Horizon) | Installed from its signed list, prepared, and given two ordinary mods and one with full access, which was compiled on the computer in six minutes. The game started with all three, reached its menu and closed again. This was a test run with a made-up session. Also started from Play with an offline account: it reached the menu and opened two downloaded maps, with a mod and a shader pack on. Not tried: a real Microsoft account, joining a server |
| Servers | Paper 26.3, Fabric 26.4.1 and NeoForge 26.3 were created, started, backed up, restored and stopped. Vanilla, Quilt and Forge servers were started up to the question about the EULA |
| More kinds of server | Leaf, Purpur, SpongeVanilla, Mohist 1.20.1, Youer 1.21.1 and Arclight NeoForge 1.21.1 were installed, started, asked for their status and stopped. They had no plugins or mods |
| A server from an instance with mods | Fabric 1.21.1 with 15 mods: the five for the game only stayed out. With one library switched off on purpose, the first start failed, Pumice took out the mod that needed it, and the second start worked |
| Inviting friends | A stand-in that only answers status requests was reached from the internet through e4mc in about 90 ms. No real player joined |
| Closing Pumice with a server open (Windows) | The question, going on in the background without the window, coming back, and saving and stopping the server |
| Modrinth and Hangar | Search, filters, installation with dependencies, updates and modpacks against the real services |
| CurseForge without a key | Search, mods with their dependencies, updates by fingerprint, changelogs and a modpack (Fabulously Optimized) through the public mirror. With the mirror made to hang, the other sources answered as fast as always. A file put into a test folder by hand was noticed and installed; a real download through the browser was not tried |
| SpigotMC through Spiget | Search, Vault from Spiget, ViaVersion and SkinsRestorer from their GitHub releases, updates |
| Server directory | Three lists at once, with their repeats joined (`play.` addresses, several addresses of one server) and players counted by our own ping |
| Resource pack merging | Six packs from Modrinth with 9,182 files, merged in half a second, and every picture compared pixel by pixel. A merge of two packs (5,109 files, 0.9 s) was looked at in the game: colours from one, textures from the other |
| Skin catalogue | Browse, search and categories from Photo2Skin, MC Skins Free and MineSkin, plus the skin of any player by name, against the real sites. Wearing a found skin was tested with an offline account only. None of the sites marks adult content; Pumice filters by words and looks at the pictures of MineSkin, which can miss something |
| Item pictures | All 1,686 items of 26.4 drawn from the game's own models and looked at; samples from 1.21.1, three mods and old numeric ids |
| Texture pack editor | Painted, resized, recoloured and put into an instance in the running app; not yet looked at inside the game |
| Merging from an instance | Two packs merged, the originals switched off, and undone again in the running app |
| World editor, map and backups | Copies of a 26.2 and a 1.21.1 world: 24,659 chunks read, and about 310 data files written back byte for byte |
| Command line | Creating, starting, listing and closing a game; crash analysis; timeline |
<!-- tested:end -->

## Built, but not tested for real

| What | Why |
|---|---|
| Sign in with Microsoft, official skins and capes, online play with a Microsoft account | Microsoft has to approve the application id of a new launcher first. The code follows the published flow and is tested against a local copy of the servers. See [microsoft-login.md](microsoft-login.md) |
| Rust Edition: updating from one build to the next, going back, modpacks, playing with a real account | Needs a Microsoft sign-in, see above. The parts are unit tested |
| CurseForge with a key of one's own, on its official host | Nobody had a key. The mirror that is used without one gives the same answers and was tried |
| Tunnels: playit.gg with an account, opening the port of a router, bore against its public server | The first two open the computer to the internet or need an account. bore.pub was down during the tests |
| Pumice in the background: the menu of its icon, stopping servers when Windows shuts down, desktops without a tray | Written and compiled, but nobody clicked the menu or shut a computer down |
| macOS beyond the automated tests: installers, the web view, the keychain, the tray | No such computer was at hand |
| Linux on a real desktop: `.deb` and `.rpm` packages, keychain, tray, graphics drivers | Only the AppImage and the command line tool were tried, see above |
| Windows on ARM | Built and unit tested by GitHub only |
| Imports from Prism, MultiMC, CurseForge, ATLauncher, GDLauncher and others | Only the Modrinth App was imported for real. The importers follow their documented formats and are tested with files made after them |
| Spigot (built with BuildTools), Folia, Pufferfish, DivineMC, Leaves, Canvas, SpongeNeo, SpongeForge, Arclight for Forge and Fabric | Not started. Quilt and Forge servers were started only up to the question about the EULA |
| OptiFine in a real game | Its file has to be downloaded by hand from its page, so only the installer was tested, with a stand-in |
| Opening an export of Pumice in other launchers | Checked against the format descriptions only |

## Known limits

* **Frame rates need Minecraft 1.21.11 or newer.** Older versions do not report them, so the lab compares only start-up time and memory there.
* **Start-up time per mod is an estimate**, read from the pauses between lines of the log. Pumice says so where it shows it.
* **The world impact check knows blocks, block entities, entities and items in player inventories and containers it can read.** Data that a mod
  keeps in its own files is not counted.
* **With three runs per side, the lab finds about six in ten real differences of 20 %.** More runs find more. It rarely claims a difference that is not there.
* **Rust Edition is the work of another project** (Horizon, unofficial). It plays the Minecraft version it was made for, runs its own mods and no Java mods, and has no timeline, sharing or lab in Pumice. Offline accounts follow the same rule as in Java instances. When Discord is open, the game itself connects to it to show what is played.
* **Mods of Rust Edition with full access are compiled on your computer.** The first one downloads about 2 GB of tools and takes some minutes. After an update of the game, some wait until their author updates them.
* **The compatibility check reads code, not intentions.** It does not see two mods that spoil each other's balance, conflicts in recipes or
  other data, or code that is made while the game runs. [What it does not see](compatibility.md#what-it-does-not-see) has the list.
* Texts are complete in the languages listed in the settings; several were translated without a native speaker checking them.
* **CurseForge without a key goes through a public mirror run by other people.** If it closes, that source needs a key; all others go on.
* The app is not signed or notarised, so Windows and macOS warn on the first start.

## Left out on purpose

| What | Why |
|---|---|
| Bedrock Edition | There is no official way for a third party to install or start it. The known ways depend on extracting packages from the Microsoft Store or on emulation, which breaks when Microsoft changes something, and the terms do not allow it |
| Maps from Planet Minecraft and minecraftmaps.com | They block or forbid automated access, so Pumice does not list them |
| Downloads of paid plugins from SpigotMC | They need an account there. Pumice opens their page in the browser |
| Control of Aternos servers | Their terms forbid automated access. Pumice links to them |
| Mods or overlays of our own inside the game | Pumice never changes the game |
| Linked worlds between two launchers | Two programs writing one world can damage it. Worlds are copied |
| Telemetry | None |
