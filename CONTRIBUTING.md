# Contributing to Pumice

Thanks for helping. Bug reports, translations, themes, crash rules, plugins and code are all welcome.

## Set up

You need [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 22 or newer, and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) of your system.

```sh
git clone https://github.com/Maxi23-1/pumice
cd pumice
cargo test                      # the core, without the desktop app
cd apps/desktop
npm install
npx tauri dev                   # the app, with hot reload
```

To work on the interface in a normal browser, which is faster:

```sh
cargo run -p pumice-cli -- --home ./.pumice-dev serve --token dev --origin http://localhost:5183
cd apps/desktop && npm run dev  # open http://localhost:5183/?token=dev
```

`--home` keeps your real launcher data out of it.

## Where things are

[ARCHITECTURE.md](ARCHITECTURE.md) has the map. The rules for Rust code are in
[docs/dev/contract.md](docs/dev/contract.md) and those for the interface in [docs/dev/ui-guide.md](docs/dev/ui-guide.md).

## Before you open a pull request

```sh
cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test
cd apps/desktop && npm run typecheck && npm test && npm run i18n
```

* One change per pull request, with a test when it fixes a bug or adds logic.
* If you change a method of the API, regenerate the types:
  `pumice api export > apps/desktop/src/api/schema.json && npm run api`.
* **Performance is a feature.** If a change adds a dependency, start-up work or background work, say what it
  costs. `pumice-bench` measures cold start, idle memory and more; see [docs/performance.md](docs/performance.md).
* Never add game files, textures, sounds, fonts or logos from Mojang or Microsoft, nor code taken from the game.

## Translations

Copy `apps/desktop/src/locales/en` to a folder named after your language, translate the values, keep `{placeholders}`
as they are, add the language to `LANGUAGES` in `apps/desktop/src/lib/i18n.ts`, and run `npm run i18n`.

Error messages have no keys: `errors.json` in each language maps the English text to its translation. The list of
all of them is `apps/desktop/scripts/error-texts.json`. After changing a text in the Rust code, run
`node scripts/collect-texts.mjs` in `apps/desktop` and update the translations.

## Themes and plugins

* Themes: [sdk/plugin/THEMES.md](sdk/plugin/THEMES.md). Send yours to the gallery with a pull request to `themes/`.
* Plugins: [sdk/plugin/README.md](sdk/plugin/README.md).

## Reporting bugs

Attach the report from *Settings, About, Copy diagnostics*. Names, tokens and addresses are removed from it.
Security problems: see [SECURITY.md](SECURITY.md).

Be kind. We are all here to play.
