# pumice-packs

Modpacks, exports, share codes, followed instances and importers.

## How a pack is applied

1. `source` turns a file, address, code or project into an archive; `formats` reads it into one model.
2. `resolve` asks the catalogues about files that are only ids. Files their authors keep to one
   website become `needsManual`, unless the same bytes are on Modrinth or already on this computer.
3. `stage` downloads into the object store and checks every hash before the instance is touched.
4. `merge` compares three maps of path to SHA-1: the installed version of the pack
   (`instances/<id>/pack.json`), the new one, and the disk.
5. `packs` writes the difference and installs the game.

| Old pack | New pack | Disk | Result |
| --- | --- | --- | --- |
| – | N | – | added |
| – | N | other | conflict `already_there`, yours stays |
| B | – | B | removed |
| B | – | changed | conflict `removed_but_changed`, yours stays |
| B | N | B | updated; a mod switched off stays off |
| B | B | changed or deleted | yours stays, no conflict |
| B | N | changed | conflict `both_changed`, yours stays |
| B | N | deleted | conflict `deleted_by_you`, stays deleted |
| B | N | other version of the mod | conflict `replaced_by_you`, yours stays |

Mods are followed across file names by project id, then mod id, then (between two versions of the pack
only) by a similar file name. `keep: { "<path>": "pack" }` turns any conflict around.

## The `.pumice` format, version 1

A zip with `pumice.json`, the embedded files under `files/`, and optionally `icon.<ext>`. The manifest
alone, with small files inline, is what followed instances use.

```json
{
  "format": "pumice",
  "formatVersion": 1,
  "name": "Friday pack",
  "version": "1.0.0",
  "summary": "optional",
  "instance": {
    "game": "java",
    "mcVersion": "1.21.1",
    "loader": { "kind": "fabric", "version": "0.16.14" },
    "javaMajor": 21,
    "memory": [512, 6144],
    "jvmPreset": "auto",
    "jvmArgs": ["-XX:+UseZGC"],
    "gameArgs": [],
    "width": 1280,
    "height": 720,
    "icon": "block:furnace",
    "color": "#d97757",
    "notes": "Markdown",
    "tags": ["friends"]
  },
  "files": [
    {
      "path": "mods/sodium.jar",
      "sha1": "40 hex digits",
      "sha512": "128 hex digits, optional",
      "size": 123,
      "name": "Sodium",
      "kind": "mod",
      "enabled": true,
      "optional": false,
      "origin": { "provider": "modrinth", "projectId": "AANobbMI", "versionId": "..." },
      "urls": ["https://cdn.modrinth.com/..."],
      "embedded": false,
      "data": "base64, for small files of a followed instance"
    }
  ],
  "notIncluded": ["Name of a mod nobody else can download"],
  "rootHash": "64 hex digits"
}
```

* Only `format`, `formatVersion`, `name`, `version`, `instance.mcVersion`, `rootHash` and, per file,
  `path`, `sha1` and `size` are required. Each file needs one of `embedded`, `data`, `urls` or `origin`.
* `path` is relative to the game folder, with forward slashes and without `.disabled`; `enabled` says that.
* `rootHash` is the SHA-256 of the document without `rootHash`, written as JSON with sorted keys and no
  white space. It proves that the file is complete and unchanged, not who made it.
* The same instance always gives the same bytes: files are sorted and every zip entry has the date 1980-01-01.
* Commands to run before or after the game are never written, and never taken from a pack. Java
  arguments pass a list of harmless kinds in both directions.

## Share codes

`PMC1-` + base 62. In blocks of 32 bytes to 43 characters: a flag, the length and bytes of the
description (deflated when shorter), 6 bytes per Modrinth version id, a varint per CurseForge file id,
and a CRC-32. Codes contain only letters, digits and the hyphen of the prefix. 40 Modrinth mods take 402
characters, 100 take 895 (checked by a test).

## What never leaves, and never comes in

`privacy.rs` names files that hold logins. They are not exported even when asked for, not taken from
packs, and not opened by importers. Importers write nothing to the other launcher; databases are read
from a temporary copy, from the tables named in `importers/modrinth.rs` only.
