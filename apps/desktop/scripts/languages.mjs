// Vite plugin: every language becomes one flat dictionary in one file. Seventeen small ones took longer to
// fetch at each start, and JSON.parse is several times faster than the same thing written as a script.
//
//   import en from "virtual:lang/en";           the texts, `{ "home.play": "Play" }`
//   import { languages } from "virtual:langs";  loaders for the others
import { readdirSync, readFileSync } from "node:fs";
import { join, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../src/locales/", import.meta.url));
const OWN = /^virtual:lang(s|\/([\w-]+))$/;

export function dictionary(lang) {
  const out = {};
  const flatten = (value, prefix) => {
    for (const [k, v] of Object.entries(value)) typeof v === "string" ? (out[`${prefix}.${k}`] = v) : flatten(v, `${prefix}.${k}`);
  };
  for (const f of readdirSync(join(ROOT, lang))) {
    // The core sends its texts in English already, so en/backend.json is only for translators.
    if (f.endsWith(".json") && !(lang === "en" && f === "backend.json")) flatten(JSON.parse(readFileSync(join(ROOT, lang, f), "utf8")), f.slice(0, -5));
  }
  return out;
}

export function languages() {
  return {
    name: "pumice-languages",
    resolveId: (id) => (OWN.test(id) ? `\0${id}` : undefined),
    load(id) {
      const m = id.startsWith("\0") && OWN.exec(id.slice(1));
      if (!m) return;
      if (!m[2]) {
        const others = readdirSync(ROOT).filter((l) => l !== "en");
        return `export const languages = {${others.map((l) => `${JSON.stringify(l)}: () => import("virtual:lang/${l}")`).join(",")}};`;
      }
      // JSON inside a string: only quotes, backslashes and two odd line ends need care.
      const text = JSON.stringify(JSON.stringify(dictionary(m[2])));
      return { code: `export default JSON.parse(${text});`, moduleSideEffects: false };
    },
    // While developing, a changed text shows up like any other change.
    handleHotUpdate({ file, server }) {
      const at = file.split(sep).join("/").split("/locales/")[1];
      if (!at) return;
      const mod = server.moduleGraph.getModuleById(`\0virtual:lang/${at.split("/")[0]}`);
      if (mod) server.moduleGraph.invalidateModule(mod);
      server.ws.send({ type: "full-reload" });
      return [];
    },
  };
}
