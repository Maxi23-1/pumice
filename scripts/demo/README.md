# The pictures of the README

One command makes everything in `docs/images/*.webp` again, for example after a change of logo:

```sh
cargo build --release -p pumice-cli
npm install --prefix apps/desktop --no-save playwright-core
python scripts/demo/make.py
```

It needs Python with Pillow, Node, and the internet (mods from Modrinth, Minecraft 1.20.1, Java and Paper: about 1.1 GB, kept in
`pumice-demo` in the temporary folder). It starts its own `pumice serve` on a demo data folder, fills it, runs a Paper server with a few
made-up friends on it, and takes the pictures at 1440×900. Running it accepts the Minecraft EULA for that demo server.

| Option | |
|---|---|
| `--only compat,gallery` | Only these pictures |
| `--keep` | Use the demo data that is already there. Without it the folder is wiped first |
| `--home DIR` | Where the demo data lives |
| `--exe FILE` | The `pumice` program, if not `target/release` |
| `--playwright DIR` | A folder that already has `node_modules/playwright-core` |
| `--png DIR` | Also keep the full-size PNG files |

`seed.py` makes up the data, `shots.mjs` lists the pictures and their clicks, `art.py` draws the textures and skins, `nbt.py` writes worlds,
`bots.py` joins the server.

## What is written by hand

Pumice itself computes every verdict shown, from data of which some is made up:

* runs of the game (play time, start-up, frame rate and memory), written into the database;
* the numbers of the lab experiment, the crash report and its log, and when the history points were taken and how they ran;
* worlds, players, screenshots, skins and resource packs;
* item pictures come from a stand-in game jar with our own textures, so that nothing of Mojang's is shown there.

The address of this computer on the hosting page is replaced with `192.168.1.20` before the picture is taken.
