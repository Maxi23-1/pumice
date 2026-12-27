// Lists every package that ends up in the app, with its licence, in docs/third-party.md.
//   node scripts/third-party.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--manifest-path", join(root, "Cargo.toml")], { maxBuffer: 1 << 28 }));

// Follow normal and build dependencies from our crates; test-only packages do not ship.
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const own = new Set(meta.workspace_members);
const seen = new Set();
const walk = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind !== "dev")) walk(d.pkg);
};
own.forEach(walk);
const crates = meta.packages
  .filter((p) => seen.has(p.id) && !own.has(p.id))
  .map((p) => ({ name: p.name, version: p.version, license: p.license ?? (p.license_file ? "see the package" : "unknown"), url: p.repository ?? `https://crates.io/crates/${p.name}` }));

// The interface is bundled, so its packages are the ones named in package.json and what they need.
const npm = new Map();
const app = join(root, "apps/desktop");
const visit = (name, from) => {
  let dir = from;
  while (!existsSync(join(dir, "node_modules", name, "package.json"))) {
    const up = dirname(dir);
    if (up === dir) return;
    dir = up;
  }
  const p = JSON.parse(readFileSync(join(dir, "node_modules", name, "package.json"), "utf8"));
  const key = `${p.name}@${p.version}`;
  if (npm.has(key)) return;
  const repo = typeof p.repository === "string" ? p.repository : p.repository?.url;
  npm.set(key, { name: p.name, version: p.version, license: p.license ?? "unknown", url: `https://www.npmjs.com/package/${p.name}`, repo });
  for (const d of Object.keys(p.dependencies ?? {})) visit(d, join(dir, "node_modules", name));
};
for (const d of Object.keys(JSON.parse(readFileSync(join(app, "package.json"), "utf8")).dependencies ?? {})) visit(d, app);

const table = (list) => {
  const rows = [...list].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
  return ["| Package | Version | Licence |", "|---|---|---|", ...rows.map((p) => `| [${p.name}](${p.url}) | ${p.version} | ${p.license.replaceAll("|", "\\|")} |`)].join("\n");
};
const text = `# Third-party software

Made by \`node scripts/third-party.mjs\`. Pumice itself is GPL-3.0-or-later; the plugin SDK in
\`sdk/\` is MIT. No code or assets of Mojang or Microsoft are part of this repository or of the
installers, see [legal.md](legal.md).

## Fonts and drawings

- Text font: [Onest](https://github.com/simpals/onest), SIL Open Font License 1.1, packaged by Fontsource.
- Pixel font of the Blocks style: our own drawing, in \`apps/desktop/scripts/blocks/glyphs.txt\`.
- Textures and landscapes: made by our own code.
- Landscapes and instance icons: our own, rendered with Blender by the scripts in [`art/`](../art/README.md).
- Icons: [Lucide](https://lucide.dev), ISC licence. The pixel icons of the Blocks style are our own redrawing of them.
- Marks of mod loaders and server software: [modrinth/code](https://github.com/modrinth/code/tree/main/packages/assets), GPL-3.0. They stand for the projects they name, which own them.
- Discord mark: [Simple Icons](https://simpleicons.org), CC0.

## Rust packages (${crates.length})

Some are only used on one operating system.

${table(crates)}

## JavaScript packages in the interface (${npm.size})

${table(npm.values())}
`;
writeFileSync(join(root, "docs/third-party.md"), text);
const odd = [...crates, ...npm.values()].filter((p) => !/MIT|Apache|BSD|ISC|Zlib|MPL|Unicode|CC0|Unlicense|0BSD|BSL|OFL|GPL/i.test(p.license));
console.log(`${crates.length} crates, ${npm.size} npm packages`);
for (const p of odd) console.log("check by hand:", p.name, p.license);
