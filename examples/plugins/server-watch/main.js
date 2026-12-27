// Asks mcsrvstat.us about a list of servers on a timer. The service caches answers for a minute or
// more, so the shortest interval is five.

const API = "https://api.mcsrvstat.us/3/";
let draft = "";
let timer;

const servers = () => pumice.storage.get("servers", []);

async function ask(address) {
  try {
    const r = await pumice.net.fetch(API + encodeURIComponent(address));
    if (!r.ok) throw new Error(`The service answered ${r.status}`);
    const s = r.json();
    return { online: s.online === true, players: s.players?.online ?? 0, max: s.players?.max ?? 0, version: s.version ?? "" };
  } catch (e) {
    pumice.log.warn(address, e);
    return { error: String(e) };
  }
}

async function check() {
  const before = await servers();
  const after = await Promise.all(before.map(async (s) => ({ ...s, ...(await ask(s.address)), checked: Date.now() })));
  // The list may have been edited while the answers were on their way.
  const current = new Set((await servers()).map((s) => s.address));
  await pumice.storage.set("servers", after.filter((s) => current.has(s.address)));
  for (const s of after) {
    const old = before.find((b) => b.address === s.address);
    if (s.online && old.online === false) {
      await pumice.notify(`${s.address} is online`, `${s.players} of ${s.max} players`);
    }
  }
  pumice.panels.refresh("servers");
  return after;
}

function schedule() {
  clearInterval(timer);
  timer = setInterval(check, Number(pumice.settings.get("minutes")) * 60_000);
}

pumice.on("settings", schedule);
pumice.commands.register("check", check);

/** @returns {PanelNode} */
function stopButton({ address }) {
  return { type: "button", label: `Stop watching ${address}`, action: "remove", value: address, style: "ghost" };
}

pumice.panels.register("servers", {
  async render() {
    const list = await servers();
    return [
      {
        type: "row",
        children: [
          { type: "input", label: "Address", action: "type", value: draft, placeholder: "play.example.com" },
          { type: "button", label: "Watch", action: "add", style: "primary" },
        ],
      },
      list.length === 0
        ? { type: "text", text: "Add a server to see when it is online.", tone: "muted" }
        : {
            type: "table",
            columns: ["Server", "Status", "Players", "Version"],
            rows: list.map((s) => [
              s.address,
              s.error ? "Unknown" : s.online === undefined ? "Checking" : s.online ? "Online" : "Offline",
              s.online ? `${s.players}/${s.max}` : "",
              s.online ? s.version : "",
            ]),
          },
      ...list.map(stopButton),
    ];
  },
  async onEvent({ action, value }) {
    const list = await servers();
    if (action === "type") draft = String(value).trim();
    if (action === "add" && /^[\w.-]+(:\d{1,5})?$/.test(draft) && !list.some((s) => s.address === draft)) {
      await pumice.storage.set("servers", [...list, { address: draft }]);
      draft = "";
      // Do not make the panel wait for the network.
      check();
    }
    if (action === "remove") await pumice.storage.set("servers", list.filter((s) => s.address !== value));
  },
});

schedule();
check();
