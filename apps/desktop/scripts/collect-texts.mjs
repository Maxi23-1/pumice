// Collects the English text of every `text!("key", "template")` in the Rust crates, and the
// `.key("...")` of errors, into src/locales/en/backend.json.
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../../crates/", import.meta.url));
const files = [];
const walk = (dir) => {
  for (const f of readdirSync(dir)) {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) {
      if (!["target", "tests", "examples"].includes(f)) walk(p);
    } else if (p.endsWith(".rs")) files.push(p);
  }
};
walk(root);

const unescape = (s) => s.replace(/\\\r?\n\s*/g, "").replace(/\\n/g, "\n").replace(/\\(["\\])/g, "$1").replace(/\\u\{([0-9a-f]+)\}/gi, (_, h) => String.fromCodePoint(parseInt(h, 16)));
const out = {};
const clashes = [];
for (const f of files) {
  const src = readFileSync(f, "utf8").split(/^\s*#\[cfg\(test\)\]/m)[0];
  for (const m of src.matchAll(/\btext!\s*\(\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\[\s\S])*)"/g)) {
    const [key, en] = [m[1], unescape(m[2])];
    if (out[key] !== undefined && out[key] !== en) clashes.push(`${key}: "${out[key]}" / "${en}" (${f})`);
    out[key] = en;
  }
}
const sorted = Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
writeFileSync(new URL("../src/locales/en/backend.json", import.meta.url), JSON.stringify(sorted, null, 2) + "\n");
console.log(`${Object.keys(sorted).length} backend texts`);
if (clashes.length) {
  console.error("Keys with two different texts:\n" + clashes.join("\n"));
  process.exit(1);
}
