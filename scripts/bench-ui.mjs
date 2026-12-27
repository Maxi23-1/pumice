// Measures how fast the interface answers, inside the real desktop app (Windows, WebView2).
//   node scripts/bench-ui.mjs path/to/Pumice.exe [runs]
// It starts the app with an empty data folder, creates 60 instances and moves between pages. A move
// ends when the new content is in the page and two frames were painted after that.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { cpus, tmpdir, totalmem, version } from "node:os";
import { join } from "node:path";

const exe = process.argv[2];
const runs = Number(process.argv[3] ?? 25);
const port = 9400 + (process.pid % 500);
const home = mkdtempSync(join(tmpdir(), "pumice-ui-"));
writeFileSync(join(home, "settings.json"), JSON.stringify({ onboarded: true, ownsGame: true }));
const app = spawn(exe, [], { env: { ...process.env, PUMICE_HOME: home, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function target() {
  for (let i = 0; i < 100; i++) {
    try {
      const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
      if (page) return page.webSocketDebuggerUrl;
    } catch {}
    await sleep(100);
  }
  throw new Error("the app did not open its debugging port");
}

const ws = new WebSocket(await target());
await new Promise((r) => (ws.onopen = r));
let id = 0;
const waiting = new Map();
ws.onmessage = (m) => {
  const v = JSON.parse(m.data);
  waiting.get(v.id)?.(v);
  waiting.delete(v.id);
};
const send = (method, params) => new Promise((r) => (waiting.set(++id, r), ws.send(JSON.stringify({ id, method, params }))));
async function run(fn, ...args) {
  const r = await send("Runtime.evaluate", { expression: `(${fn})(...${JSON.stringify(args)})`, awaitPromise: true, returnByValue: true });
  if (r.result.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? "the page failed");
  return r.result.result.value;
}

const summary = (s) => {
  const v = [...s].sort((a, b) => a - b);
  const at = (q) => Math.round(v[Math.floor(q * (v.length - 1))] * 100) / 100;
  return { median: at(0.5), p25: at(0.25), p75: at(0.75), min: at(0), max: at(1), samples: s };
};

await sleep(1500);
await run(async () => {
  const rpc = (method, params) => window.__TAURI_INTERNALS__.invoke("rpc", { method, params });
  for (let i = 0; i < 60; i++) await rpc("instances.createRecord", { name: `Bench ${i}`, mcVersion: "1.21.1" });
});
await sleep(1500);

/** Go to `hash` and wait until `text` shows inside the page. */
const move = async (hash, text) => {
  const t = performance.now();
  location.hash = hash;
  const main = () => document.querySelector(".main");
  while (!main()?.textContent.includes(text)) {
    if (performance.now() - t > 8000) throw new Error(`"${text}" never appeared at ${hash}`);
    await new Promise((r) => setTimeout(r, 0));
  }
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  return performance.now() - t;
};

const actions = {};
const first = await run(move, "/instance/bench-1", "Bench 1");
const switches = [];
for (let i = 0; i < runs; i++) switches.push(await run(move, `/instance/bench-${2 + (i % 40)}`, `Bench ${2 + (i % 40)}`));
actions["Open an instance for the first time"] = summary([first]);
actions["Switch to another instance"] = summary(switches);
const home_ = [];
for (let i = 0; i < runs; i++) {
  await run(move, "/instance/bench-1", "Bench 1");
  home_.push(await run(move, "/", "Bench 40"));
}
actions["Go back to a library of 60"] = summary(home_);
const heap = await run(() => performance.memory?.usedJSHeapSize ?? null);

ws.close();
app.kill();
await sleep(800);
rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
console.log(
  JSON.stringify(
    {
      kind: "ui",
      actions,
      heapMb: heap && Math.round((heap / 1048576) * 10) / 10,
      environment: { os: version(), cpu: cpus()[0].model.trim(), threads: cpus().length, memoryMb: Math.round(totalmem() / 1048576), date: new Date().toISOString().slice(0, 10) },
    },
    null,
    2,
  ),
);
