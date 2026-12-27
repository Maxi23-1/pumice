// Turns the JSON files made by pumice-bench into docs/performance.md tables and charts.
//   node scripts/bench-report.mjs bench/results
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const dir = process.argv[2] ?? "bench/results";
const all = readdirSync(dir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => ({ file: f, ...JSON.parse(readFileSync(join(dir, f), "utf8")) }));
const NAMES = { fabric: "Fabric", quilt: "Quilt", forge: "Forge", neoforge: "NeoForge", optifine: "OptiFine" };
const what = (r) => {
  const loader = r.loader?.kind ?? r.loader;
  return `Minecraft ${r.version}${loader ? ` with ${NAMES[loader] ?? loader}` : ""}`;
};
const kind = (k) => all.filter((r) => r.kind === k);
const n = (v, d = 0) => (v == null ? "n/a" : v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }));
const spread = (s, d = 0) => (s?.median == null ? "n/a" : `${n(s.median, d)} (${n(s.p25, d)} to ${n(s.p75, d)})`);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

/** Horizontal bars with the spread as a thin line. Reads on light and dark pages. */
function chart(name, title, unit, rows) {
  const W = 760;
  const left = 210;
  const row = 40;
  const top = 58;
  const H = top + rows.length * row + 14;
  const max = Math.max(...rows.map((r) => r.p75 ?? r.value)) * 1.12;
  const x = (v) => left + (v / max) * (W - left - 110);
  const bars = rows
    .map((r, i) => {
      const y = top + i * row;
      const end = x(r.value);
      return `<text x="${left - 14}" y="${y + 18}" text-anchor="end" class="l${r.own ? " own" : ""}">${esc(r.label)}</text>
<rect x="${left}" y="${y + 4}" width="${Math.max(2, end - left).toFixed(1)}" height="20" rx="5" class="${r.own ? "a" : "b"}"/>
${r.p25 != null && r.p75 !== r.p25 ? `<path d="M${x(r.p25).toFixed(1)} ${y + 14}H${x(r.p75).toFixed(1)}" class="w"/>` : ""}
<text x="${(Math.max(end, x(r.p75 ?? 0)) + 10).toFixed(1)}" y="${y + 19}" class="v">${n(r.value, r.value < 10 ? 1 : 0)} ${unit}</text>`;
    })
    .join("\n");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="${esc(title)}">
<style>
text{font:14px ui-sans-serif,system-ui,"Segoe UI",sans-serif;fill:#57534e}
.t{font-size:17px;font-weight:650;fill:#1c1917}.own{font-weight:650;fill:#1c1917}.v{font-weight:600;fill:#1c1917}
.a{fill:#1f78e0}.b{fill:#a8a29e}.w{stroke:#1c1917;stroke-width:2;stroke-linecap:round;opacity:.55}
@media (prefers-color-scheme:dark){text{fill:#a8a29e}.t,.own,.v{fill:#f5f5f4}.a{fill:#4c9dff}.b{fill:#78716c}.w{stroke:#f5f5f4}}
</style>
<text x="0" y="22" class="t">${esc(title)}</text>
${bars}
</svg>
`;
  mkdirSync("docs/images", { recursive: true });
  writeFileSync(`docs/images/${name}.svg`, svg);
  return `![${title}](images/${name}.svg)`;
}

const bar = (r, key) => ({ label: r.name, value: r[key].median, p25: r[key].p25, p75: r[key].p75, own: r.name.startsWith("Pumice") });
const apps = kind("app");
const by = (key) => apps.filter((r) => r[key]?.median != null).sort((a, b) => a[key].median - b[key].median);
const out = [];
const env = all[0]?.environment;

if (apps.length) {
  out.push("## Start-up and memory", "");
  out.push(chart("bench-window", "Time until the window is there", "ms", by("windowMs").map((r) => bar(r, "windowMs"))), "");
  out.push(chart("bench-memory", "Memory while idle, all processes", "MB", by("idlePrivateMb").map((r) => bar(r, "idlePrivateMb"))), "");
  out.push("| Launcher | Window, ms | Ready, ms | Idle memory, MB | Peak, MB | Processes | Idle CPU, % |", "| --- | --- | --- | --- | --- | --- | --- |");
  for (const r of by("idlePrivateMb"))
    out.push(`| ${r.name} | ${spread(r.windowMs)} | ${spread(r.readyMs)} | ${spread(r.idlePrivateMb)} | ${n(r.peakPrivateMb.median)} | ${r.processes} | ${n(r.idleCpuPercent.median, 1)} |`);
  out.push("");
}
const installs = kind("install");
if (installs.length) {
  out.push("## Installing", "", "| What | First instance, s | Second instance, s | Check every file, s | Downloaded, MB |", "| --- | --- | --- | --- | --- |");
  const s = (v) => ({ median: v.median / 1000, p25: v.p25 / 1000, p75: v.p75 / 1000 });
  for (const r of installs) out.push(`| ${what(r)} | ${spread(s(r.firstMs), 1)} | ${spread(s(r.secondMs), 2)} | ${spread(s(r.verifyMs), 2)} | ${n(r.downloadedBytes / 1048576)} |`);
  out.push("");
}
const launches = kind("launch");
if (launches.length) {
  out.push("## Launching", "", "| What | From click to Java, ms | From Java to playable, s |", "| --- | --- | --- |");
  for (const r of launches)
    out.push(`| ${what(r)}, ${r.world ? "into a world" : "to the menu"} | ${spread(r.prepareMs)} | ${n(r.readyMs.median / 1000, 1)} (${n(r.readyMs.p25 / 1000, 1)} to ${n(r.readyMs.p75 / 1000, 1)}) |`);
  out.push("");
}
for (const r of kind("ui")) {
  out.push("## Moving around", "", "| Action | ms |", "| --- | --- |");
  for (const [name, s] of Object.entries(r.actions)) out.push(`| ${name} | ${spread(s, 1)} |`);
  out.push("");
}
for (const r of kind("core")) {
  out.push(`## Core operations with ${r.instances} instances`, "", "| Operation | ms |", "| --- | --- |");
  const names = { openMs: "Open the core", firstListMs: "First list of instances", listMs: "List again", getMs: "Read one instance", settingsMs: "Read settings", contentMs: "List the content of an instance" };
  for (const [k, s] of Object.entries(r.operations)) out.push(`| ${names[k] ?? k} | ${spread(s, 2)} |`);
  out.push("");
}
const machine = env ? `Measured on ${env.date}: ${env.os}, ${env.cpu}, ${env.threads} threads, ${n(env.memoryMb / 1024)} GB of memory.` : "";
const doc = readFileSync("docs/performance.md", "utf8");
const [start, end] = ["<!-- results:start -->", "<!-- results:end -->"];
const i = doc.indexOf(start);
const j = doc.indexOf(end);
if (i < 0 || j < 0) throw new Error("docs/performance.md has no results markers");
writeFileSync("docs/performance.md", `${doc.slice(0, i + start.length)}\n\n${machine}\nNumbers are medians; the middle half of the runs is in brackets.\n\n${out.join("\n")}\n${doc.slice(j)}`);
console.log(`${all.length} results`);
