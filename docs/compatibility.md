# Will it start?

Minecraft with mods usually tells you that two of them do not fit by closing. Pumice looks first. It reads the
mods the way Java and the loader will, and says what will go wrong, how sure it is, why, and what would fix it.
Nothing is started, and nothing leaves your computer.

The check runs by itself after every change, also when you drop files into the folder by hand. The page
**Compatibility** of an instance has the result. The play button only stops you when the game will certainly
crash, and "Play anyway" is always there. When you add or update mods, the same check runs on the plan before
anything is written.

```sh
pumice check "My pack"          # ends with 20 when the game will crash
pumice check "My pack" --why    # with the evidence
pumice check "My pack" --fix    # does the first fix of everything that will crash
```

## What it looks at

| Evidence | What is compared |
| --- | --- |
| **What the mods say** | Dependencies, versions, `breaks` and `conflicts`, bundled libraries, duplicates, loader, Minecraft and Java version. Exceptions in `config/fml.toml` and `config/fabric_loader_dependencies.json` count, and so does Sinytra Connector |
| **Code** | Every class, method and field that a mod uses from another mod, from the loader or from the game. It is looked up in the files that are really installed, through parents and interfaces, and with what mixins add |
| **Mixins** | Whether the class, the method and the place that a mixin wants to change exist. Whether two mods want the same place and only one of them can have it. Priorities, `require`, optional configs and plugins are taken into account |
| **Files** | Damaged files, the same Java package in two mods on Forge and NeoForge (a crash since 1.17), different copies of one library, classes made for a newer Java |
| **Known cases** | A short list of pairs that no metadata mentions, each with its source |
| **Your own experience** | What crash reports and the search for a bad change have shown on this computer, and which files have already started together. This is a table in Pumice's database, and it is never sent anywhere |

### Names of the game

A mod is compiled against one naming of the game. Fabric and Quilt use intermediary names up to 1.21.11, NeoForge uses Mojang's, and from
26.1 on the game itself has readable names. Pumice compares with the files the game will really use: the
remapped jar of the loader, or the game translated once with the official mapping of Fabric. If the game has never been
installed, the parts that need it are skipped and the page says so.

## How sure is it?

| Level | Meaning |
| --- | --- |
| **Will crash** | The code is certain to run while the game starts, and it cannot work |
| **Probably** | It cannot work, and the mod needs it, but it runs only at some later moment |
| **May misbehave** | One of two changes gets lost, or a mod expects another version of one it can do without |
| **Information** | Good to know, no action needed |

A false alarm is worse than silence, so doubt always lowers the level or hides a finding:

* Code in a `try` that catches the error, behind a check for the other mod, or that nothing leads to, is not reported.
* Mixins that a plugin of the mod switches on and off are not reported, because the plugin may already know. The
  exception are mixins for a mod that is needed anyway.
* Many mods carry code for several versions of an optional partner, and use the part that fits. Parts of which little
  fits are passed over when others do.
* What only a bundled part asks for does not count on Fabric, which leaves such a part out when it does not fit.
* When exactly these files have started before, a finding drops to *May misbehave* at most, and says so.
* "This works for me" hides a finding for exactly these files. When one of them changes, it is judged again.

## What the buttons do

*Find versions that work together* tries other versions of the mods involved, checks the whole instance with each
of them, and takes the newest one with which the finding is gone and no new one appears. *Install*, *Switch on*,
*Switch off*, *Keep only the newest* and *Switch off this part of Lithium* do what they say. Everything lands in the
timeline, so it can be undone.

## How well it works

<!-- numbers:start -->

Measured on 27 December 2026 with mods and packs from Modrinth.

**Packs that work must not raise an alarm.** The mods of four packs, as they are published:

| Pack | Loader | Mods | Will crash | Probably | May misbehave |
| --- | --- | --- | --- | --- | --- |
| Create+ 6.0.0 Alpha f | NeoForge 1.21.1 | 150 | 0 | 1 | 1 |
| Slimes Adventure | Fabric 1.21.1 | 144 | 0 | 0 | 1 |
| Zombie Invade 100 Days 2.3 | Forge 1.20.1 | 143 | 0 | 0 | 1 |
| Fabulously Optimized 16.1.0 Alpha 3 | Fabric 26.4.1 | 43 | 0 | 0 | 0 |

The four remarks are true as far as we can tell from the code. In Create+, *Sable Beyond* calls a method of *Sable* whose result has another
type since, so Java will not find it. That happens in an event of the game, not at the start, which is why the pack starts. Whether
players ever notice the others is open.

**Pairs that do not work must be found.** 22 combinations with the wrong version of Sodium, Iris, Create, Indium and others, and ten
combinations that fit:

| | Found | Said to crash | False alarms |
| --- | --- | --- | --- |
| With everything Pumice knows | 22 of 22 | 21 | 0 of 10 |
| With the version demands of the authors switched off, from code and known cases alone | 22 of 22 | 4 | 0 of 10 |

The second line matters because authors often forget to say what they need. *Create: Enchantment Industry 2.0.0* accepts every
Create 6, and does not work with 6.0.10. Only the code gives it away, and "Find versions that work together" moved it to 2.5.4c in five seconds.

**What this does not prove.** The bad pairs come from well-known mods, and most were chosen because their authors rule each other
out. The rules were tuned on these same packs. Nobody started the game to confirm each answer. Expect worse results with
rare mods, and please [report](https://github.com/Maxi23-1/pumice/issues) false alarms.

**Speed**, on the computer described in [performance.md](performance.md), with a build that is not fully optimised and other work going on:

| | 43 mods | 143 to 150 mods |
| --- | --- | --- |
| First time, every file and the game are read | 9 s | 8 to 14 s |
| After adding one mod | | 0.6 s |
| Nothing new | 0.3 s | 0.2 to 0.5 s |
| Most memory of the whole process, first time / afterwards | 135 / 55 MB | 165 / 70 MB |

The index of these 480 files takes 170 MB on disk.

<!-- numbers:end -->

## What it does not see

* **Behaviour.** Two mods that both change the damage of a sword fit together in every technical sense.
* **Data.** Recipes, tags, loot tables, shaders and models are not compared here.
* **Code that is made while the game runs**: reflection, coremods in JavaScript, class processors. If a mod adds a method
  that way and another one uses it, the check would not know.
* **Decisions made by plugins** of mixin configs. Most conflicts there are left out, so some real ones are missed.
* **Several `@Inject` with `cancellable` at the start of the same method** are legal and common. They are listed in the
  tool *Mixins*, not here.
* **Fabric mods that run through Sinytra Connector** are translated while they load. Only their metadata is looked at.
* **Quilt** is checked like Fabric. There was no separate calibration.
* **Servers.** The check is about the client that Pumice starts.

`pumice launch` does not ask before it starts something that will crash. Scripts can run `pumice check` first.

## Adding a known case

If two mods crash together and nothing in their files says so, add it to
[`known.json`](../crates/pumice-content/src/compat/known.json):

```json
{
  "id": "optifine-renderer",
  "a": { "ids": ["optifine", "optifabric"] },
  "b": { "ids": ["sodium", "embeddium"], "versions": [">=0.5"] },
  "minecraft": [">=1.16"],
  "certainty": "will_crash",
  "why": "Both replace the way the world is drawn.",
  "drop": "a",
  "source": "https://…",
  "hits": [["optifabric 1.14.3", "sodium 0.5.8"]],
  "misses": [["optifabric 1.14.3", "lithium 0.11.2"]]
}
```

* `ids` are the ids of the mods without punctuation. `versions`, `loaders` and `minecraft` can be left out.
* `why` is one sentence for players. `node apps/desktop/scripts/collect-texts.mjs` hands it to the translators.
* `source` is a page where the authors or a report say it. Cases without one are not accepted.
* `hits` and `misses` are pairs the case is and is not about. `cargo test -p pumice-content known` checks them.

Two more lists in that file help with the words. `moved` tells which mod old packages belong to, so that a missing
class can be named after its mod. `switches` tells in which file a mod can switch off single mixins.

## Inside

Every jar is read once and kept as an index by its hash in `cache/compat`: classes, members, what they use grouped
by owner, mixins. So a second check only compares indexes, and adding a mod reads one file. The cache cleans itself up above
600 MB and can be deleted at any time.

The code is in [`crates/pumice-content/src/compat`](../crates/pumice-content/src/compat): `read.rs` reads a jar, `platform.rs`
the game and the loader, `world.rs` puts all of them together and finds what is missing, `findings.rs` decides how bad it
is and says it, `fix.rs` finds and applies fixes.
