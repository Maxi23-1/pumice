# Pumice themes

A theme is a JSON file named `<id>.pumice-theme.json`. With images or fonts it is a zip,
`<id>.pumicetheme`, with `theme.json` and the files inside. The editor in Settings writes both, and
[examples/themes](../../examples/themes) has eight to start from.

```json
{
  "pumiceTheme": 1,
  "id": "deep-sea",
  "name": "Deep Sea",
  "author": "You",
  "version": "1.0.0",
  "license": "MIT",
  "modes": ["dark"],
  "style": "classic",
  "seed": { "accent": "#35c6d8", "tint": 0.9, "contrast": 0.5, "hue": 225 },
  "tokens": {
    "all": { "--p-radius-m": "16px" },
    "dark": { "--p-bg": "#04111d" }
  },
  "css": ".card { background-image: linear-gradient(#35c6d810, transparent); }"
}
```

Only `pumiceTheme`, `id`, `name` and `seed` are required.

* **`seed`** produces a complete palette: the `accent`, how much of its hue `tint`s the greys, the
  `contrast` between surfaces, an optional `hue` for the greys, and `black` for a true black background.
* **`tokens`** replace single results. `dark` and `light` win over `all`.
* **`style`** is the structure of the app: `classic`, or `blocks` with a blocky look.
* **`modes`** says which modes the theme was made for.
* **`layout`** holds suggested layout defaults. The app writes and reads it.
* **`fonts`**: `[{ "family": "My Font", "file": "my.woff2", "weight": "100 900", "italic": false }]`.
* **`preview`** is an image of the package for the list.

## Tokens

Values are parsed by type. Anything else is an error that names the token.

| Type | Tokens |
| --- | --- |
| colour | `--p-bg` `--p-sheet` `--p-card` `--p-raise` `--p-hover` `--p-press` `--p-side` `--p-line` `--p-line-strong` `--p-ink` `--p-ink-2` `--p-ink-3` `--p-accent` `--p-accent-hover` `--p-accent-press` `--p-accent-ink` `--p-accent-text` `--p-accent-soft` `--p-accent-line` `--p-ok` `--p-warn` `--p-danger` `--p-info` (each of these four with `-soft`) `--p-scrim` |
| three numbers, `0 8 18` | `--p-shadow` |
| font list | `--p-font` `--p-font-display` `--p-font-mono` |
| number | `--p-weight` `--p-weight-strong` `--p-density` |
| length | `--p-text-xs` to `--p-text-3xl`, `--p-radius-s` `-m` `-l` `-full`, `--p-border` `--p-gap` `--p-pad` `--p-control` `--p-control-s` `--p-row` |
| shadow | `--p-elev-1` `--p-elev-2` `--p-elev-3` `--p-edge` `--p-edge-press` |
| time | `--p-fast` `--p-med` `--p-slow` |
| curve | `--p-ease` |

Colours are hex, `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color-mix()`,
`transparent`, or `var()` of another colour token. Lengths use `px`, `rem` or `em`, and `calc()` may
combine them with tokens. The launcher warns when text would have less contrast than 4.5:1.

## Custom CSS

Most themes do not need it. When yours does:

* It is parsed and written again, and what is not allowed is left out. `themes.validate` lists it.
* It applies to everything below `body`, but not to `html` and `body` themselves, nor to protected
  dialogs such as sign-in and plugin permissions. Use tokens for the whole window, or `#root`.
* It comes last in the cascade, so `!important` is never needed and is removed.
* Allowed at-rules: `@media`, `@supports`, `@container`, `@keyframes`, `@layer` (its contents are
  kept). Fonts go into `fonts`.
* `url()` names an image of the package. Web addresses do not work.
* `position: fixed`, a `z-index` above 100, text in `content`, and selectors on what users type
  (`[value]`) or on addresses (`[href]`, `[src]`) are removed.
* Inside CSS, `--p-*` tokens follow the same types as above.

Class names of the app are not a stable interface yet and may change between versions.
