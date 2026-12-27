# Command line

`pumice` does everything the window does, without a window. It is made for scripts and AI agents as much as for
people. It comes with the desktop app, and as a single file on the releases page.

```sh
pumice instance create "Speedy" --version 1.21.1 --loader fabric
pumice add Speedy sodium lithium iris
pumice launch Speedy
```

## For programs and agents

* `--json` (or `PUMICE_JSON=1`) prints one JSON document on stdout. Progress and errors go to stderr as JSON lines.
* It never asks questions. Commands that delete need `--yes`; without it they explain what would happen and stop.
* Exit codes are stable:

| Code | Meaning | | Code | Meaning |
| --- | --- | --- | --- | --- |
| 0 | Done | | 7 | Not allowed |
| 1 | Internal error | | 8 | Not supported here |
| 2 | Wrong parameters | | 9 | Disk error |
| 3 | Not found | | 10 | Damaged file |
| 4 | Conflict, or `--yes` missing | | 11 | Another program or service failed |
| 5 | Network | | 130 | Cancelled |
| 6 | Sign in first | | 20 | `check`: the game will crash |

* Errors look like `{"error":{"code":"not_found","message":"…","hint":"…"}}`.
* `--home <folder>` or `PUMICE_HOME` uses another data folder, which is handy for tests.

### Recipes

```sh
# The newest Fabric instance with performance mods, as JSON
pumice --json instance create Bot --version latest --loader fabric
pumice --json add Bot sodium lithium ferrite-core

# Which command would start it? Nothing secret is printed.
pumice --json launch Bot --dry-run

# Launch into a world, and get every state change as a line
pumice --json launch Bot --world "Test World"

# Will it start? Looks at the code of all mods without starting the game. Ends with 20 when it will crash.
pumice --json check Bot || pumice check Bot --fix

# Why did it crash? Fixes come with the method and parameters that apply them.
pumice --json crash Bot | jq '.findings[0].fixes'

# Would removing Create break a world?
pumice --json content impact Bot mods/create.jar

# Something broke after an update: look, then go back
pumice timeline list Bot
pumice timeline restore Bot <id>
```

## For AI assistants

`pumice mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server. The common operations are tools, and the
assistant can find and call every other method with `pumice_find`, `pumice_describe` and `pumice_call`.

```json
{ "mcpServers": { "pumice": { "command": "pumice", "args": ["mcp"] } } }
```

`--access` decides what it may do:

| | |
| --- | --- |
| `read` | Look only |
| `write` (default) | Also create, install, update and launch. Nothing that deletes data, no accounts, no commands or Java arguments, no files outside Pumice, no downloads from addresses of its own, and no consents such as the EULA of a server |
| `full` | Everything, including running programs. Mod pages, logs and chat can hold text that tries to give an assistant orders, so choose this only for a session you watch |

## Every method

The short commands cover everyday work. Behind them is the complete API that the window uses:

```sh
pumice api list                       # every method with one line of explanation
pumice api describe worlds.backup     # its parameters and result, as JSON Schema
pumice call worlds.backup '{"instance":"bot","world":"Test World"}'
echo '{"query":"terrain"}' | pumice call content.search -
pumice api export                     # the whole schema
```

`pumice serve` offers the same over HTTP on 127.0.0.1, protected by a token, with events as a stream at `/events`.

## Commands

| Command | What it does |
| --- | --- |
| `instance list, show, create, install, change, duplicate, rename, delete, path, size` | Instances |
| `launch`, `ps`, `kill` | Play |
| `crash` | Explain the last crash |
| `search`, `add` | Find and install mods, packs, shaders and plugins |
| `content list, remove, enable, disable, update, check, impact` | What an instance has |
| `pack inspect, install, update, export, share` | Modpacks and share codes |
| `timeline list, snapshot, diff, restore, undo, fork` | Go back in time |
| `world list, backup, backups, restore, export` | Worlds |
| `account list, login, offline, use, remove` | Accounts |
| `import detect, scan, run` | Bring instances from other launchers |
| `java list, install, remove`, `versions` | Java and Minecraft versions |
| `completions bash, zsh, fish, powershell, elvish` | Shell completion |

`pumice help <command>` has the details.
