# Legal notes

**Pumice is not an official Minecraft product. It is not approved by or associated with Mojang or Microsoft.**

## You need to own the game

Pumice does not include Minecraft or any part of it, and it is not a way to get the game for free. You need a legally
obtained copy of Minecraft: Java Edition. The launcher downloads the official files from Mojang's own servers, the same
ones the official launcher uses, onto your computer and for your use.

Offline accounts exist for single player, for tests and for private servers without account checks:

* In builds with Microsoft sign-in, they unlock after you have signed in once with an account that owns the game.
* In builds without it (see [microsoft-login.md](microsoft-login.md)), you have to state that you own the game.

## What is never in this repository or in the installers

* Game code, textures, sounds, fonts or logos from Mojang or Microsoft. The "Blocks" theme, its font and every picture in
  the launcher are original works. The optional *game textures* setting reads them from your own installed copy.
* Mods, modpacks, OptiFine, Forge, or any other third-party content. They are downloaded from their official source when you ask.
* Client modifications. Pumice never adds its own mods or code to your game.

## Third-party services

Pumice talks to these services only when you use the feature that needs them. Their terms were reviewed in December
2026; the details, with links, are in [research/content-sources.md](research/content-sources.md) and
[research/accounts-and-services.md](research/accounts-and-services.md).

| Service | Used for | Notes |
| --- | --- | --- |
| Mojang | Game files, versions, Java, accounts, skins | Minecraft EULA |
| Modrinth | Content and server directory | Public API |
| NewMinecraftServers, Lunar Client ServerMappings | Server directory | Public API; open data under MIT. Pumice pings the servers it shows from the second one |
| Photo2Skin, MC Skins Free, MineSkin | Skins to look at and wear | Public APIs, asked only while you look at the catalogue. Skins belong to their authors; each one links to its page |
| CurseForge | Content | Asked through `api.curse.tools`, a public mirror run by third parties, unless you enter a key of your own. Files come from CurseForge itself. Authors can opt out of downloads by other programs, and that is respected. The terms of CurseForge do not foresee such mirrors, so this source may disappear |
| Spiget | Plugins from SpigotMC | Public API, not run by SpigotMC. Free plugins only; paid ones are links |
| Hangar, PaperMC, Purpur, Leaf, Pufferfish, DivineMC, Leaves, Canvas, Sponge, Arclight, MohistMC | Server software and plugins | Public interfaces of each project; downloaded on your click, never bundled |
| Fabric, Quilt, Forge, NeoForge | Mod loaders | Forge asks launchers not to hide its site: please consider [supporting it](https://files.minecraftforge.net) |
| Eclipse Adoptium, Azul | Java builds | |
| Horizon (dl.playhorizon.dev, GitHub) | Rust Edition: the game, its mods and the tool that builds them | An unofficial project, LGPL-3.0. Only its official, signed releases are used. The project asks launchers to let in only people who own Minecraft: Java Edition. Offline accounts follow the same rule as for the Java Edition: they need an account that owns the game to have been added here once. The game then plays without a session, a mode of its own. Its signal that somebody is playing is switched off |
| e4mc, bore.pub | Relays that let friends reach your server or world | Only after you agree. Free services of open-source projects. They carry the traffic and see the addresses of the players |
| playit.gg | Optional tunnel with an address that stays | Never bundled: their program comes from their own release after your click, you sign in to your own account, and [their terms](https://playit.gg/terms) apply |

Descriptions of mods can contain pictures from other sites. Pumice fetches them itself, without cookies or a referrer, and
never from addresses of your own network. There is no telemetry: Pumice sends nothing about you to anybody.

Planet Minecraft, minecraftmaps.com, Aternos and several server lists do not allow automated access, or did not at the
time of the review. Pumice does not read them. Maps come from CurseForge, from the page of Hielke and from the releases
of their makers on GitHub.

## Licence

Pumice is free software under the [GNU GPL v3 or later](../LICENSE). Why GPL and not MIT: a launcher handles accounts
and runs programs, so people should always be able to see and rebuild what they run. The GPL keeps every distributed
fork open, and stops closed versions with adverts or tracking. Themes and plugins talk to Pumice through a documented
interface and may use any licence; the plugin type definitions in `sdk/` are MIT for that reason.

Minecraft is a trademark of Microsoft Corporation.
