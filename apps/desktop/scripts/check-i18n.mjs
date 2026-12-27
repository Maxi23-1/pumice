// Fails when a language is missing keys, has unknown ones, or changes the placeholders, and when
// the source uses a key that does not exist in English.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const src = fileURLToPath(new URL("../src/", import.meta.url));
const flat = (v, prefix, out = {}) => {
  for (const [k, x] of Object.entries(v)) typeof x === "string" ? (out[`${prefix}.${k}`] = x) : flat(x, `${prefix}.${k}`, out);
  return out;
};
const load = (lang) => {
  const dir = join(src, "locales", lang);
  return Object.assign({}, ...readdirSync(dir).map((f) => flat(JSON.parse(readFileSync(join(dir, f), "utf8")), f.slice(0, -5))));
};
const holes = (s) => [...s.matchAll(/\{(\w+)/g)].map((m) => m[1]).sort().filter((x, i, a) => a.indexOf(x) === i).join();

const en = load("en");
const errors = JSON.parse(readFileSync(new URL("error-texts.json", import.meta.url), "utf8"));
const problems = [];
for (const lang of readdirSync(join(src, "locales")).filter((l) => l !== "en")) {
  const other = load(lang);
  const said = {};
  for (const k of Object.keys(other).filter((k) => k.startsWith("errors."))) {
    said[k.slice(7)] = other[k];
    delete other[k];
  }
  const untold = errors.filter((e) => !(e in said));
  const old = Object.keys(said).filter((e) => !errors.includes(e));
  if (untold.length) problems.push(`${lang}: ${untold.length} error texts missing, for example ${JSON.stringify(untold.slice(0, 3))}`);
  if (old.length) problems.push(`${lang}: ${old.length} unknown error texts, for example ${JSON.stringify(old.slice(0, 3))}`);
  for (const e of errors) if (e in said && holes(e) !== holes(said[e])) problems.push(`${lang}: placeholders differ in the error ${JSON.stringify(e)}`);
  const missing = Object.keys(en).filter((k) => !(k in other));
  const extra = Object.keys(other).filter((k) => !(k in en));
  if (missing.length) problems.push(`${lang}: ${missing.length} missing, for example ${missing.slice(0, 5).join(", ")}`);
  if (extra.length) problems.push(`${lang}: ${extra.length} unknown, for example ${extra.slice(0, 5).join(", ")}`);
  for (const k of Object.keys(other)) if (k in en && holes(en[k]) !== holes(other[k])) problems.push(`${lang}: placeholders differ in ${k}`);
}

const used = new Map();
const walk = (dir) => {
  for (const f of readdirSync(dir)) {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) f !== "locales" && walk(p);
    else if (/\.tsx?$/.test(f) && !/\.test\./.test(f)) for (const m of readFileSync(p, "utf8").matchAll(/\bt\(\s*"([\w.-]+)"/g)) used.set(m[1], p);
  }
};
walk(src);
for (const [k, p] of used) if (!(k in en)) problems.push(`unknown key ${k} in ${p.slice(src.length)}`);

if (!existsSync(join(src, "locales/en/backend.json"))) problems.push("run `node scripts/collect-texts.mjs` first");
console.log(`${Object.keys(en).length} keys, ${used.size} used literally, ${readdirSync(join(src, "locales")).length} languages`);
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
