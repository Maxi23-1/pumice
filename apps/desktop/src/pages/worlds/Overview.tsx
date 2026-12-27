import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { Difficulty, NbtBackup, WorldPatch } from "../../api/types";
import { ago, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { Button, confirm, Empty, SearchField, Segmented, Setting, Switch, TextField, toast, toastError } from "../../ui/kit";
import { friendly, type FriendlyRule, GROUP_ORDER } from "./rules";
import { DIFFICULTIES, MODES } from "./shared";
import type { TabProps } from "./World";

const TIMES = { sunrise: 0, noon: 6000, sunset: 12000, midnight: 18000 } as const;
/** Since 26.1 parts of level.dat live in files of their own. */
const SIDE_FILES = ["game_rules", "weather", "world_clocks"];

export default function Overview(props: TabProps) {
  const w = () => props.world;
  const d = () => props.details;
  const off = () => w().open;
  const at = () => ({ instance: w().instance, world: w().folder });

  const save = async (settings: WorldPatch) => {
    try {
      await call("worlds.setSettings", { ...at(), settings });
    } catch (e) {
      toastError(e);
      await props.refresh();
    }
  };
  const hardcore = async (v: boolean) => {
    if (v && !(await confirm({ title: t("worlds.hardcoreTitle"), body: t("worlds.hardcoreBody"), confirm: t("worlds.hardcoreOn"), tone: "danger", icon: "heart" }))) return;
    await save({ hardcore: v });
  };
  const part = () => {
    const x = (d().dayTime ?? 0) % 24000;
    return (Object.keys(TIMES) as (keyof typeof TIMES)[]).findLast((k) => x >= TIMES[k] && x < TIMES[k] + 1000) ?? "";
  };
  const setTime = (k: string) => {
    const now = d().dayTime ?? 0;
    // Always forward, so the day counter never goes back.
    let next = now - (now % 24000) + TIMES[k as keyof typeof TIMES];
    if (next <= now) next += 24000;
    return save({ dayTime: next });
  };
  const sky = () => (d().thundering ? "thunder" : d().raining ? "rain" : "clear");

  const [filter, setFilter] = createSignal("");
  const rules = createMemo(() => d().gamerules.map(friendly));
  const groups = createMemo(() => {
    const f = filter().trim().toLowerCase();
    const hit = rules().filter((r) => !f || `${r.title} ${r.hint} ${r.name}`.toLowerCase().includes(f));
    return GROUP_ORDER.map((g) => ({ id: g, rules: hit.filter((r) => r.group === g).sort((a, b) => Number(!!b.hint) - Number(!!a.hint)) })).filter((g) => g.rules.length);
  });
  const setRule = async (r: FriendlyRule, value: string) => {
    if (value === r.value) return;
    try {
      await call("worlds.setGamerule", { ...at(), name: r.name, value });
    } catch (e) {
      toastError(e);
      await props.refresh();
    }
  };

  return (
    <div class="col gap-l">
      <LastChange {...props} />
      <section class="wd-section">
        <h2>{t("worlds.playSettings")}</h2>
        <div class="card" inert={off()}>
          <Setting title={t("worlds.gameMode")} hint={w().gameMode ? t(`worlds.modeHint_${w().gameMode}`) : undefined}>
            <Segmented label={t("worlds.gameMode")} value={w().gameMode ?? "survival"} onChange={(gameMode) => save({ gameMode })} options={MODES.map((v) => ({ value: v, label: t(`worlds.mode_${v}`) }))} />
          </Setting>
          <Show when={d().info.dataVersion || w().difficulty}>
            <Setting title={t("worlds.difficulty")} hint={w().hardcore ? t("worlds.diffHardcore") : w().difficulty ? t(`worlds.diffHint_${w().difficulty}`) : undefined}>
              <Segmented<Difficulty> label={t("worlds.difficulty")} value={w().difficulty ?? "normal"} onChange={(difficulty) => save({ difficulty })} options={DIFFICULTIES.map((v) => ({ value: v, label: t(`worlds.diff_${v}`) }))} />
            </Setting>
            <Setting title={t("worlds.diffLock")} hint={t("worlds.diffLockHint")}>
              <Switch checked={d().difficultyLocked} label={t("worlds.diffLock")} onChange={(difficultyLocked) => save({ difficultyLocked })} />
            </Setting>
          </Show>
          <Setting title={t("worlds.cheats")} hint={t("worlds.cheatsHint")}>
            <Switch checked={w().cheats} label={t("worlds.cheats")} onChange={(cheats) => save({ cheats })} />
          </Setting>
          <Setting title={t("worlds.hardcore")} hint={t("worlds.hardcoreHint")}>
            <Switch checked={w().hardcore} label={t("worlds.hardcore")} onChange={hardcore} />
          </Setting>
          <Setting title={t("worlds.time")} hint={t("worlds.timeHint")}>
            <Segmented label={t("worlds.time")} value={part()} onChange={setTime} options={Object.keys(TIMES).map((v) => ({ value: v, label: t(`worlds.time_${v}`) }))} />
          </Setting>
          <Setting title={t("worlds.weather")} hint={t("worlds.weatherHint")}>
            <Segmented
              label={t("worlds.weather")}
              value={sky()}
              onChange={(v) => save({ raining: v !== "clear", thundering: v === "thunder" })}
              options={[
                { value: "clear", label: t("worlds.weather_clear"), icon: "sun" },
                { value: "rain", label: t("worlds.weather_rain"), icon: "droplet" },
                { value: "thunder", label: t("worlds.weather_thunder"), icon: "zap" },
              ]}
            />
          </Setting>
        </div>
      </section>

      <Show when={rules().length}>
        <section class="wd-section">
          <header class="row between wrap">
            <div>
              <h2>{t("worlds.rules")}</h2>
              <p class="hint">{t("worlds.rulesHint")}</p>
            </div>
            <SearchField value={filter()} onInput={setFilter} placeholder={t("worlds.findRule")} fieldStyle={{ width: "260px" }} />
          </header>
          <div class="wd-rules" inert={off()}>
            <For each={groups().map((g) => g.id)} fallback={<Empty icon="search" title={t("common.noResults")} />}>
              {(id) => (
                <div class="wd-rulegroup">
                  <h3>{t(`worlds.group_${id}`)}</h3>
                  <div class="card">
                    <For each={(groups().find((g) => g.id === id)?.rules ?? []).map((r) => r.name)}>
                      {(name) => {
                        const r = createMemo<FriendlyRule>((old) => rules().find((x) => x.name === name) ?? old!);
                        return (
                          <Setting title={r().title} hint={r().hint || undefined}>
                            <Show
                              when={r().kind === "bool"}
                              fallback={
                                <TextField
                                  size="s"
                                  fieldStyle={{ width: r().kind === "int" ? "104px" : "180px" }}
                                  inputmode={r().kind === "int" ? "numeric" : undefined}
                                  value={r().value}
                                  aria-label={r().title}
                                  onCommit={(v) => {
                                    if (r().kind === "int" && !/^-?\d+$/.test(v.trim())) {
                                      toast({ tone: "warn", title: t("worlds.wholeNumber") });
                                      void props.refresh();
                                    } else void setRule(r(), v.trim());
                                  }}
                                />
                              }
                            >
                              <Switch checked={r().value === "true"} label={r().title} onChange={(v) => setRule(r(), String(v))} />
                            </Show>
                          </Setting>
                        );
                      }}
                    </For>
                  </div>
                </div>
              )}
            </For>
          </div>
        </section>
      </Show>
    </div>
  );
}

/** Every change keeps the file as it was. This offers the way back. */
function LastChange(props: TabProps) {
  const [last, setLast] = createSignal<{ backup: NbtBackup; path: string }>();
  const files = () => {
    const base = `saves/${props.world.folder}`;
    return [`${base}/level.dat`, ...(props.details.newLayout ? SIDE_FILES.map((f) => `${base}/data/minecraft/${f}.dat`) : [])];
  };
  const load = async () => {
    const all = await Promise.all(files().map(async (path) => ({ path, backup: (await call("nbt.backups", { instance: props.world.instance, path }).catch(() => []))[0] })));
    setLast(all.filter((x): x is { path: string; backup: NbtBackup } => !!x.backup).sort((a, b) => b.backup.createdAt - a.backup.createdAt)[0]);
  };
  // `details` is replaced after every change of the world.
  const _ = useQuery("nbt.backups", () => ({ instance: props.world.instance, world: props.world.folder }), { on: (e) => (e.type === "worldsChanged" && e.instance === props.world.instance ? (void load(), true) : false) });
  void load();
  const undo = async () => {
    const x = last()!;
    const target = { instance: props.world.instance, path: x.path };
    try {
      await call("nbt.undo", target);
    } catch (e) {
      if ((e as { key?: string }).key !== "error.nbt.changedSince") throw e;
      if (!(await confirm({ title: t("worlds.undoAnywayTitle"), body: t("worlds.undoAnywayBody"), confirm: t("common.undo"), tone: "danger" }))) return;
      await call("nbt.undo", { ...target, force: true });
    }
    await props.refresh();
    toast({ tone: "ok", title: t("worlds.undone") });
  };
  return (
    <Show when={_() && last()}>
      {(x) => (
        <div class="wd-undo">
          <span class="grow">
            <span class="soft">{t("worlds.lastChange")}</span> <span class="muted">{ago(x().backup.createdAt)}</span>
          </span>
          <Button size="s" tone="ghost" icon="undo-2" disabled={props.world.open} onClick={undo}>
            {t("worlds.undoChange")}
          </Button>
        </div>
      )}
    </Show>
  );
}
