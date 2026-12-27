# Interface guide

Read this, then `src/ui/kit.tsx`, `src/styles/*.css`, `src/lib/*.ts`, `src/shell/actions.tsx` and
`src/pages/home/Home.tsx` (the reference page) before writing a page.

## Look

Soft stone surfaces on three levels (`--p-bg` frame, `--p-sheet` page, `--p-card` card), one accent, generous
radii, little chrome. Hierarchy comes from size, weight and space, not from borders or colour. One primary
button per view. Icons from the kit only. Pixel drawings (blocks, landscapes) are the decoration.

* Colours, radii, spacing, fonts and durations only through tokens. No literal colours outside `ui/art.tsx`
  and `ui/landscape.tsx`. Every page must work in dark, light, compact, roomy, right-to-left and the "Blocks"
  style, with the dock on any side, from 960x600 up.
* Page CSS lives next to the page, inside `@layer page`, with class names prefixed by the page.
* Put `data-part="..."` on elements that themes may want to reach.
* Motion: only `transform` and `opacity`, at most `--p-slow`, never something the user waits for.

## Behaviour

* Data comes from `useQuery` / `useRaw` with the events that invalidate it. Old data stays visible while new data
  loads. First load shows `Skeleton`s of the final shape; never a blank page or a full-page spinner.
* Long work returns a `TaskInfo`: `waitTask(info)`. Progress shows where the user started it (see `Card` in Home)
  and in the activity menu. Buttons with async handlers show their own spinner.
* Every list has an `Empty` state that says what to do next, and an `ErrorNote` with retry.
* Lists that can pass 100 rows use `VirtualList`. Images use `loading="lazy"` and ask the core for the size they need.
* Destructive actions use `confirm()`, say what happens, and prefer undo (`toast` with action) when the core can revert.
* Right click opens the same actions as the "more" button (`openMenu`). Rows are reachable by keyboard.
* Search boxes react while typing (`debounce: 220`). Filters live in the URL with `setQuery`, so back works.
* Register page commands with `useCommands` so that Ctrl K finds them.

## Text

* All text through `t("namespace.key", args)`. Each page owns one file `src/locales/en/<namespace>.json`; use only your
  own namespace plus `common`, `shell`. Text from the core (`Text`) goes through `tx()`. Dates, sizes, numbers through
  the helpers in `lib/i18n.ts`. Plurals: `{count, one: # mod, other: # mods}`.
* Plain words, sentence case, short. Explain the effect, not the mechanism. A ten-year-old should understand it.

## Types

`src/api/types.ts` is generated from Rust. Use `call`/`useQuery` with it. Do not redeclare types that exist there.
Regenerate with: build the CLI, `pumice api export > src/api/schema.json`, `npm run api`.

## Checking your work

`pumice serve` + `npm run dev`, then screenshots in dark and light with a headless browser. Look at every
screenshot critically: alignment, clipped text, contrast, empty and error states. `npx tsc --noEmit` must be clean.
