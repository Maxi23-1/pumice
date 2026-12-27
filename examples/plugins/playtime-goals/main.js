// Records the length of every session per day, compares the week with a goal and draws a chart.

const DAY = 86_400_000;
const { t } = pumice;

const dayKey = (time) => new Date(time).toISOString().slice(0, 10);
const hours = (ms) => Math.round((ms / 3_600_000) * 10) / 10;

/** The last seven days, oldest first. */
function weekDays(now = Date.now()) {
  return Array.from({ length: 7 }, (_, i) => dayKey(now - (6 - i) * DAY));
}

async function week() {
  const days = await pumice.storage.get("days", {});
  const keys = weekDays();
  const values = keys.map((k) => days[k] ?? 0);
  return { days, keys, values, total: values.reduce((a, b) => a + b, 0) };
}

pumice.on("game", async (state) => {
  if (state.phase !== "exited" && state.phase !== "crashed") return;
  if (!state.spawnedAt || !state.endedAt) return;

  const before = await week();
  const key = dayKey(state.endedAt);
  const days = { ...before.days, [key]: (before.days[key] ?? 0) + (state.endedAt - state.spawnedAt) };
  // Two months are plenty for the chart and keep the file small.
  const oldest = dayKey(Date.now() - 60 * DAY);
  for (const k of Object.keys(days)) if (k < oldest) delete days[k];
  await pumice.storage.set("days", days);

  const goal = pumice.settings.get("hours") * 3_600_000;
  const after = await week();
  if (before.total < goal && after.total >= goal && pumice.settings.get("notify")) {
    await pumice.notify(t("reached", { goal: pumice.settings.get("hours") }), { command: "week" });
  }
  pumice.panels.refresh("goals");
});

pumice.commands.register("week", async () => {
  const { total } = await week();
  return { hours: hours(total), goal: pumice.settings.get("hours") };
});

pumice.panels.register("goals", {
  async render() {
    const { keys, values, total } = await week();
    const goal = pumice.settings.get("hours");
    const played = (await pumice.call("instances.list"))
      .filter((i) => i.playTimeSecs > 0)
      .sort((a, b) => b.playTimeSecs - a.playTimeSecs)
      .slice(0, 3);
    return {
      type: "card",
      title: t("title"),
      children: [
        {
          type: "progress",
          value: hours(total) / goal,
          label: t("progress", { done: hours(total), goal }),
          tone: hours(total) >= goal ? "ok" : "accent",
        },
        {
          type: "chart",
          kind: "bar",
          labels: keys.map((k) => k.slice(5)),
          series: [{ name: t("played"), values: values.map(hours) }],
          unit: "h",
        },
        { type: "heading", text: t("top"), level: 3 },
        {
          type: "list",
          empty: t("empty"),
          items: played.map((i) => ({ title: i.name, subtitle: i.mcVersion, meta: `${hours(i.playTimeSecs * 1000)} h` })),
        },
        { type: "button", label: t("reset"), action: "reset", style: "ghost", confirm: t("resetConfirm") },
      ],
    };
  },
  async onEvent({ action }) {
    if (action !== "reset") return;
    const { days, keys } = await week();
    for (const k of keys) delete days[k];
    await pumice.storage.set("days", days);
  },
});
