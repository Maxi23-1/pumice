// node shots.mjs <ui> <port> <token> <out> [names]: one PNG per picture of the README. Run through make.py.
import { createRequire } from "node:module";
import { join } from "node:path";

const [ui, port, token, out, only] = process.argv.slice(2);
const { chromium } = createRequire(join(process.env.PLAYWRIGHT_HOME, "x.js"))("playwright-core");

const rpc = async (method, params = {}) => {
  const r = await fetch(`http://127.0.0.1:${port}/rpc/${method}`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(params),
  });
  if (!r.ok) throw new Error(`${method}: ${await r.text()}`);
  return r.json();
};

const WORLD = "/worlds/harvest-valley/Willow%20Farm";
const merge = (await rpc("respack.projects"))[0].id;
const group = (await rpc("sync.groups"))[0].id;
const experiment = (await rpc("lab.experiments"))[0].id;

// steps: a selector to click, or {rclick}, {scroll}, {drag: [x, y, dx, dy]}
const SHOTS = [
  { name: "home", path: "/", wait: 6000 },
  { name: "home-light", path: "/", mode: "light" },
  { name: "home-blocks", path: "/", theme: "blocks" },
  { name: "discover", path: "/discover?instance=harvest-valley", wait: 7000 },
  { name: "world", path: WORLD },
  { name: "player", path: `${WORLD}/players`, steps: [".it-slot[aria-label^='Diamond Pickaxe']"] },
  { name: "nbt", path: `${WORLD}/data` },
  { name: "hosting", path: "/servers/hosting/friends-of-the-valley", wait: 4000, hide: true },
  { name: "timeline", path: "/instance/harvest-valley/timeline", mode: "light", steps: ["text=Before the big update"] },
  { name: "crash", path: "/instance/cherry-grove/logs", steps: ["text=See what happened"] },
  { name: "impact", path: "/instance/harvest-valley/content", steps: [{ rclick: "text=Farmer's Delight" }, { click: "[role=menuitem]:has-text('Remove')", wait: 4000 }] },
  { name: "lab", path: `/instance/harvest-valley/performance/lab/${experiment}`, wait: 4000 },
  { name: "merge", path: `/tools/merge/${merge}?tab=files`, wait: 4000, steps: [".tl-cover[aria-label^='Stone']"] },
  { name: "compat", path: "/instance/old-favourites/compat", wait: 6000, before: ["compat.check", { instance: "old-favourites", fresh: true }] },
  { name: "sync", path: `/tools/sync/${group}` },
  { name: "wardrobe", path: "/wardrobe", wait: 4000, moving: true, steps: ["button:text-is('Elytra')", "button:text-is('Walk')", { drag: [262, 300, 150, 0] }] },
  { name: "gallery", path: "/gallery", wait: 4000, steps: [".btn-group button >> nth=0"] },
  { name: "insights", path: "/insights", wait: 4000 },
];

const wanted = only ? SHOTS.filter((s) => only.split(",").includes(s.name)) : SHOTS;
// Playwright's own browser, or the one Windows has anyway.
const browser = await chromium.launch().catch(() => chromium.launch({ channel: "msedge" }));
for (const s of wanted) {
  if (s.before) await rpc(...s.before);
  await rpc("settings.update", { patch: { ui: { theme: s.theme ?? null, mode: s.mode ?? "dark" } } });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: s.mode ?? "dark", locale: "en-US", reducedMotion: s.moving ? "no-preference" : "reduce" });
  const page = await context.newPage();
  const problems = [];
  page.on("pageerror", (e) => problems.push(e.message));
  await page.goto(`${ui}/?bridge=http://127.0.0.1:${port}&token=${token}#${s.path}`);
  await page.waitForTimeout(s.wait ?? 2500);
  for (const step of s.steps ?? []) {
    try {
      if (typeof step === "string" || step.click) await page.locator(step.click ?? step).first().click({ timeout: 6000 });
      else if (step.rclick) await page.locator(step.rclick).first().click({ button: "right", timeout: 6000 });
      else if (step.scroll) await page.evaluate((y) => (document.querySelector(".main .scroll").scrollTop = y), step.scroll);
      else if (step.drag) {
        const [x, y, dx, dy] = step.drag;
        await page.mouse.move(x, y);
        await page.mouse.down();
        await page.mouse.move(x + dx, y + dy, { steps: 12 });
        await page.mouse.up();
      }
      await page.waitForTimeout(step.wait ?? 900);
    } catch (e) {
      problems.push(`step ${JSON.stringify(step)}: ${e.message.split("\n")[0]}`);
    }
  }
  await page.mouse.move(1439, 899);
  // Pictures arrive after the page: wait for every one in view, then for it to fade in.
  await page
    .waitForFunction(() => [...document.images].filter((i) => { const b = i.getBoundingClientRect(); return b.width && b.bottom > 0 && b.top < innerHeight; }).every((i) => i.complete && i.naturalWidth > 0), null, { timeout: 20000 })
    .catch(() => problems.push("pictures still missing after 20 s"));
  await page.waitForTimeout(1500);
  // The address of this computer in the home network does not belong in a public picture.
  if (s.hide)
    await page.evaluate(() => {
      const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let n; (n = walk.nextNode()); ) n.textContent = n.textContent.replace(/\b(?:\d{1,3}\.){3}\d{1,3}\b/g, "192.168.1.20");
    });
  await page.screenshot({ path: `${out}/${s.name}.png` });
  console.log(s.name, problems.join(" | ") || "ok");
  await context.close();
}
await rpc("settings.update", { patch: { ui: { theme: null, mode: "dark" } } });
await browser.close();
