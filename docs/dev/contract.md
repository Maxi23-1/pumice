# Engineering contract

Rules and interfaces that every crate and every page of Pumice follows. Read this first.

## Shape

```
apps/desktop/src (SolidJS)  ─┐
apps/desktop/src-tauri       ├─► pumice-core ─► feature crates ─► pumice-base
crates/pumice-cli (CLI, MCP) ┘
```

* `pumice-base`: context (`Ctx`), settings, events, tasks, downloads, cache, instance model, content
  lock, object store, RPC registry. Read its source before writing anything; use it, do not redo it.
* A feature crate exposes `register(&mut Registry)`, `register_assets(&mut AssetRegistry)` and
  `init(&Ctx)`. Everything a user can do is a registry method. The UI, the CLI, MCP and plugins all
  call the same methods.
* A crate only edits its own folder. If something is missing from `pumice-base`, work around it
  locally and say so in the final report.

## Rust rules

* Edition 2024, stable toolchain, no `unsafe` unless there is no other way (then explain it).
* Errors: `pumice_base::Result`. Messages are plain English for players, say what happened, and use
  `.hint()` for what to do. No `unwrap`/`expect` on anything that comes from outside.
* User-visible text made by the backend (task titles, stages, explanations) uses `text!("key", "English {arg}", arg = v)`
  with literal keys. Never translate in Rust.
* Methods are named `namespace.verb`, take one params struct (`#[serde(rename_all = "camelCase")]`,
  `JsonSchema`, doc comment on every non-obvious field) and return typed values. Timestamps are `i64`
  milliseconds. Paths inside an instance are forward-slash strings relative to the game folder.
* Methods that take an instance accept `instance: String` and resolve it with `ctx.instances.find()`.
* Anything longer than ~300 ms is a task: `ctx.tasks.spawn(&ctx, TaskSpec::new(kind, title).subject(id), |ctx, t| async move { ... })`,
  returning `TaskInfo`. Report progress, honour `t.check()?` in loops.
* Blocking file or CPU work goes through `fsx::blocking`.
* Untrusted paths go through `fsx::safe_join`. Archives go through `zipx`. Every write of user data is
  atomic (`fsx::write_atomic` / `write_json`). Deletions go to the trash (`fsx::trash_or_remove`).
* HTTP only through `ctx.net`. Cache catalogue answers with `get_json_cached`. Never log tokens,
  never put them in URLs, errors or events.
* No work at start-up. `init` may subscribe to events; it must not touch disk or network.
* Dependencies: use `workspace = true` when the crate is in the root manifest; otherwise add the
  smallest well-maintained crate with `default-features = false`. Every dependency costs start-up
  time and size, so justify it.
* Tests: real unit tests next to the code, with fixtures generated in the test or tiny files under
  `tests/fixtures`. No test may need the network by default; network tests are `#[ignore]`d and named `live_*`.
* Comments explain why, not what. No dead code, no TODO left behind, no `println!`.

Build with your own target folder so that parallel builds do not block each other:
`CARGO_TARGET_DIR=C:/pumice-target/<crate> cargo test -p pumice-<crate>`.

## Namespaces

| Crate | Namespaces |
| --- | --- |
| core | `app`, `settings`, `tasks`, `instances` |
| game | `versions`, `game`, `java`, `tuning`, `horizon` |
| accounts | `accounts`, `skins` |
| content | `content`, `sources` |
| packs | `packs`, `share`, `importers`, `sync`, `timeline` |
| worlds | `worlds`, `nbt`, `servers`, `serverlist`, `screenshots` |
| hosting | `hosting`, `tunnels` |
| insight | `crash`, `stats`, `perf`, `bisect` |
| respack | `respack` |
| extend | `themes`, `plugins` |

## Binary assets

The UI loads images from `assetUrl("/provider/...")`. Providers: `instance` (core), `skin` and `head`
(accounts), `screenshot`, `world-icon` and `server-icon` (worlds), `mod-icon` (content), `respack` (respack),
`theme` and `plugin` (extend), `game-texture` (game: textures read from the user's own client jar).
