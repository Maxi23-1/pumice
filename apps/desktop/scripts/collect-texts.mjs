// Collects the English texts of the Rust crates for translators:
// - every `text!("key", "template")` goes to src/locales/en/backend.json;
// - the sentences of `compat/known.json` go there too, as `compat.known.<id>`;
// - errors have no key. Their messages and hints go to scripts/error-texts.json, and the English
//   template itself is the key in src/locales/<lang>/errors.json.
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
    } else if (f.endsWith(".rs") && !/^(.*_)?tests?\.rs$|testkit/.test(f)) files.push(p);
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

// The known cases of the compatibility check keep their sentence next to the rule.
for (const k of JSON.parse(readFileSync(join(root, "pumice-content/src/compat/known.json"), "utf8")).cases) out[`compat.known.${k.id}`] = k.why;

const errors = new Set();
const string = String.raw`"((?:[^"\\]|\\[\s\S])*)"`;
const made = [
  new RegExp(String.raw`Error::\w+\(\s*(?:[\w:]+,\s*)?(?:format!\(\s*)?${string}`, "g"),
  new RegExp(String.raw`\.(?:hint|ctx|with_ctx|context)\(\s*(?:\|\|\s*)?(?:format!\(\s*)?${string}`, "g"),
  new RegExp(String.raw`\b(?:refused?|invalid|err)\(\s*(?:&\w+,\s*)?(?:format!\(\s*)?${string}`, "g"),
];
// Sentences that reach an error through a variable: from this comment to the end of the item.
const marked = /\/\/ i18n-texts\n[\s\S]*?\n[}\]]/g;
// `{}`, `{name}` and `{name:?}` become `{1}`, `{name}` and `{name}`.
const plain = (s) => {
  let n = 0;
  return unescape(s).replace(/\{(\w*)(?::[^{}]*)?\}/g, (_, name) => `{${name || ++n}}`).replace(/\{\{/g, "{").replace(/\}\}/g, "}");
};
for (const f of files) {
  if (/pumice-(cli|bench)/.test(f)) continue;
  const src = readFileSync(f, "utf8").split(/^\s*#\[cfg\(test\)\]/m)[0];
  for (const re of made) for (const m of src.matchAll(re)) if (/\p{L}{3}/u.test(m[1].replace(/\{.*?\}/g, ""))) errors.add(plain(m[1]));
  for (const [part] of src.matchAll(marked)) for (const m of part.matchAll(new RegExp(string, "g"))) if (/^[A-Z{].* .*\p{L}{3}/u.test(m[1])) errors.add(plain(m[1]));
}
writeFileSync(new URL("error-texts.json", import.meta.url), JSON.stringify([...errors].sort(), null, 2) + "\n");
console.log(`${errors.size} error texts`);

const sorted = Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
writeFileSync(new URL("../src/locales/en/backend.json", import.meta.url), JSON.stringify(sorted, null, 2) + "\n");
console.log(`${Object.keys(sorted).length} backend texts`);
if (clashes.length) {
  console.error("Keys with two different texts:\n" + clashes.join("\n"));
  process.exit(1);
}
