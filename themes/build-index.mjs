// Writes themes/index.json, the list behind "Community themes", from the theme files in
// examples/themes. Run it after changing one of them and before publishing:
//
//   node themes/build-index.mjs
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const RAW = "https://raw.githubusercontent.com/Maxi23-1/pumice/main/examples/themes/";
const here = (p) => fileURLToPath(new URL(p, import.meta.url));
const dir = here("../examples/themes/");
const out = here("index.json");
const old = existsSync(out) ? JSON.parse(readFileSync(out, "utf8")) : { serial: 0, items: [], revoked: [] };

const items = readdirSync(dir)
  .filter((f) => f.endsWith(".pumice-theme.json"))
  .sort()
  .map((f) => {
    // Git serves the file with these line endings, whatever this computer uses.
    const text = readFileSync(dir + f, "utf8").replace(/\r\n/g, "\n");
    const x = JSON.parse(text);
    const sha256 = createHash("sha256").update(text).digest("hex");
    const before = old.items.find((i) => i.id === x.id)?.versions.find((v) => v.sha256 === sha256);
    return {
      id: x.id,
      name: x.name,
      author: x.author ?? "",
      description: x.description ?? "",
      license: x.license ?? "",
      homepage: x.homepage ?? "",
      modes: x.modes,
      style: x.style ?? "classic",
      seed: x.seed,
      hasCss: !!x.css,
      versions: [{ version: x.version ?? "1.0.0", url: RAW + f, sha256, size: Buffer.byteLength(text), publishedAt: before?.publishedAt ?? Date.now() }],
    };
  });

if (JSON.stringify(items) === JSON.stringify(old.items)) {
  console.log("nothing changed");
} else {
  // The launcher refuses a signed list that is older than one it has seen, or past its date.
  const next = { serial: old.serial + 1, expires: Date.now() + 365 * 86_400_000, items, revoked: old.revoked ?? [] };
  writeFileSync(out, `${JSON.stringify(next, null, 2)}\n`);
  console.log(`${items.length} themes, serial ${next.serial}`);
}
