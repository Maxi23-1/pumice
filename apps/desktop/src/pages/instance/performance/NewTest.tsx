// Plan an experiment: what is different, where, and how often.
import { createMemo, createSignal, For, type JSX, Match, Show, Switch } from "solid-js";
import type { LabCreateParams, Patch, Variant } from "../../../api/types";
import { bytes, num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { Button, Checkbox, Icon, type IconName, SearchField, Segmented, Select, Skeleton, TextField } from "../../../ui/kit";
import { SubHead } from "../content/SubHead";
import { isMod, useInst } from "../data";
import { EntryIcon } from "../parts";
import { moment, titleOf } from "../timeline/model";
import { about, median } from "./format";
import { start } from "./Lab";

type Kind = "memory" | "java" | "mods" | "point";
const KINDS: [Kind, IconName][] = [
  ["memory", "memory-stick"],
  ["java", "coffee"],
  ["mods", "blocks"],
  ["point", "history"],
];
const kindOf = (p?: LabCreateParams): Kind => {
  const types = new Set(p?.variants?.flatMap((v) => (v.patches ?? []).map((x) => x.type)));
  return types.has("snapshot") ? "point" : types.has("mods") ? "mods" : types.has("jvm") ? "java" : "memory";
};

let seed: LabCreateParams | undefined;
/** Fill the form of the next visit with an idea. */
export const startFrom = (p?: LabCreateParams) => void (seed = p);

export function NewTest() {
  const d = useInst();
  const from = seed;
  seed = undefined;
  const patches = from?.variants?.flatMap((v) => v.patches ?? []) ?? [];
  const pick = <T extends Patch["type"]>(type: T) => patches.filter((p): p is Extract<Patch, { type: T }> => p.type === type);
  const [kind, setKind] = createSignal<Kind>(kindOf(from));
  const [sizes, setSizes] = createSignal<number[]>(pick("memory").flatMap((p) => (p.memory.mode === "fixed" ? [p.memory.max_mb] : [])));
  const [presets, setPresets] = createSignal<string[]>(pick("jvm").flatMap((p) => p.preset ?? []));
  const [args, setArgs] = createSignal("");
  const [off, setOff] = createSignal<string[]>(pick("mods").flatMap((p) => p.disable ?? []));
  const [find, setFind] = createSignal("");
  const [point, setPoint] = createSignal(pick("snapshot")[0]?.id);
  const [world, setWorld] = createSignal(from?.world ?? "");
  const [rounds, setRounds] = createSignal<"3" | "5" | "8">("5");

  const info = useQuery("app.info");
  const list = useQuery("tuning.presets");
  const worlds = useQuery("worlds.list", () => ({ instance: d.id }));
  const past = useQuery("timeline.list", () => kind() === "point" && { instance: d.id });
  const runs = useQuery("stats.sessions", () => ({ instance: d.id, limit: 5 }));
  const flip = <T,>(set: (f: (l: T[]) => T[]) => void, v: T) => set((l) => (l.includes(v) ? l.filter((x) => x !== v) : [...l, v]));

  const total = () => info()?.totalRamMb ?? 8192;
  // The system, the graphics driver and Java itself need their part.
  const choices = () => [2048, 3072, 4096, 6144, 8192, 10240, 12288, 16384].filter((m) => m <= Math.min(24576, total() - Math.round(2048 + total() * 0.15)));
  const mods = createMemo(() => (d.content() ?? []).filter((c) => isMod(c) && c.entry.enabled));
  const byId = createMemo(() => new Map(past()?.entries.map((e) => [e.id, e])));

  const variants = createMemo<Variant[]>(() => {
    const now: Variant = { name: t("lab.asNow"), patches: [] };
    switch (kind()) {
      case "memory":
        return [...sizes()].sort((a, b) => a - b).map((mb) => ({ name: bytes(mb * 1048576), patches: [{ type: "memory", memory: { mode: "fixed", min_mb: 512, max_mb: mb } }] }));
      case "java": {
        const chosen: Variant[] = (list() ?? []).filter((p) => presets().includes(p.id)).map((p) => ({ name: tx(p.title), patches: [{ type: "jvm", preset: p.id, args: null }] }));
        const own = args().match(/(?:[^\s"]+|"[^"]*")+/g);
        if (own) chosen.push({ name: t("lab.ownOptions"), patches: [{ type: "jvm", preset: null, args: own.map((a) => a.replace(/"/g, "")) }] });
        return chosen.length === 1 ? [now, ...chosen] : chosen;
      }
      case "mods": {
        const names = mods().filter((m) => off().includes(m.entry.path)).map((m) => m.entry.name);
        return names.length ? [now, { name: names.length === 1 ? t("lab.without", { name: names[0]! }) : t("lab.withoutMany", { count: names.length }), patches: [{ type: "mods", enable: [], disable: off() }] }] : [];
      }
      case "point": {
        const e = byId().get(point() ?? "");
        return e ? [now, { name: e.label ?? moment(e.at), patches: [{ type: "snapshot", id: e.id }] }] : [];
      }
    }
  });
  const problem = () => (variants().length > 6 ? t("lab.tooMany") : variants().length < 2 ? t(`lab.need_${kind()}`) : undefined);
  // The same sum as in the core, so that the number does not jump.
  const secs = createMemo(() => {
    const begin = (median((runs()?.items ?? []).flatMap((s) => (s.startupMs ? [s.startupMs] : []))) ?? 45_000) / 1000;
    const n = Math.max(2, variants().length);
    return n * +rounds() * (begin + (world() ? 90 : 3) + 12) + n * (begin + 20);
  });
  const go = () =>
    start(d, { instance: d.id, name: from && kindOf(from) === kind() ? from.name : t(`lab.name_${kind()}`), world: world() || null, variants: variants(), repetitions: +rounds(), durationSecs: 60, warmupSecs: 30 }, secs());

  return (
    <div class="pf-new">
      <SubHead title={t("lab.newTitle")} back={() => navigate(d.at("performance"))} />
      <div class="card pf-form">
        <Part title={t("lab.whatDiffers")}>
          <div class="ins-symptoms pf-kinds" role="radiogroup" aria-label={t("lab.whatDiffers")}>
            <For each={KINDS}>
              {([k, icon]) => (
                <button type="button" role="radio" aria-checked={kind() === k} onClick={() => setKind(k)}>
                  <Icon name={icon} />
                  <b>{t(`lab.kind_${k}`)}</b>
                  <span class="muted">{t(`lab.kind_${k}Hint`)}</span>
                </button>
              )}
            </For>
          </div>
        </Part>
        <Part title={t(`lab.pick_${kind()}`)}>
          <Switch>
            <Match when={kind() === "memory"}>
              <div class="row wrap gap-s">
                <For each={choices()}>
                  {(m) => (
                    <button type="button" class="chip" aria-pressed={sizes().includes(m)} onClick={() => flip(setSizes, m)}>
                      {bytes(m * 1048576)}
                    </button>
                  )}
                </For>
              </div>
            </Match>
            <Match when={kind() === "java"}>
              <Show when={list()} fallback={<Skeleton h="34px" />}>
                <div class="row wrap gap-s">
                  <For each={list()!.filter((p) => p.id !== "auto")}>
                    {(p) => (
                      <button type="button" class="chip" aria-pressed={presets().includes(p.id)} title={tx(p.description)} onClick={() => flip(setPresets, p.id)}>
                        {tx(p.title)}
                      </button>
                    )}
                  </For>
                </div>
              </Show>
              <TextField class="mono" value={args()} onInput={setArgs} placeholder="-XX:+UseZGC" aria-label={t("lab.ownOptions")} icon="code" />
              <span class="hint">{t("lab.ownOptionsHint")}</span>
            </Match>
            <Match when={kind() === "mods"}>
              <Show when={mods().length > 8}>
                <SearchField size="s" value={find()} onInput={setFind} placeholder={t("common.search")} aria-label={t("common.search")} />
              </Show>
              <div class="pf-pick">
                <For each={mods().filter((m) => m.entry.name.toLowerCase().includes(find().trim().toLowerCase()))} fallback={<span class="muted">{t("common.noResults")}</span>}>
                  {(m) => (
                    <div onClick={() => flip(setOff, m.entry.path)}>
                      <Checkbox checked={off().includes(m.entry.path)} onChange={() => flip(setOff, m.entry.path)} label={m.entry.name} />
                      <EntryIcon url={m.iconUrl} name={m.entry.name} size={26} />
                      <span class="truncate">{m.entry.name}</span>
                    </div>
                  )}
                </For>
              </div>
            </Match>
            <Match when={kind() === "point"}>
              <Show when={past()} fallback={<Skeleton h="38px" w="60%" />}>
                <Select
                  label={t("lab.pick_point")}
                  placeholder={t("lab.pick_point")}
                  value={point()}
                  onChange={setPoint}
                  options={past()!.entries.slice(0, 200).map((e) => ({ value: e.id, label: `${moment(e.at)} · ${titleOf(e, byId())}` }))}
                />
              </Show>
            </Match>
          </Switch>
        </Part>
        <Part title={t("lab.where")} hint={t(world() ? "lab.whereWorld" : "lab.whereMenu")}>
          <Select label={t("lab.where")} value={world()} onChange={setWorld} options={[{ value: "", label: t("lab.onlyStart"), icon: "timer" }, ...(worlds() ?? []).map((w) => ({ value: w.folder, label: w.name, icon: "globe" as const }))]} />
        </Part>
        <Part title={t("lab.howOften")} hint={t(`lab.rounds_${rounds()}`)}>
          <Segmented label={t("lab.howOften")} value={rounds()} onChange={setRounds} options={(["3", "5", "8"] as const).map((value) => ({ value, label: t("lab.times", { count: num(+value) }) }))} />
        </Part>
        <footer>
          <Show when={!problem()} fallback={<span class="grow muted">{problem()}</span>}>
            <span class="grow pf-versus">
              <For each={variants()}>
                {(v, i) => (
                  <>
                    <Show when={i()}>
                      <span class="muted">{t("lab.versus")}</span>
                    </Show>
                    <b>{v.name}</b>
                  </>
                )}
              </For>
              <span class="muted">{t("lab.takes", { time: about(secs()) })}</span>
            </span>
          </Show>
          <Button tone="primary" size="l" icon="flask-conical" disabled={!!problem()} onClick={go}>
            {t("lab.start")}
          </Button>
        </footer>
      </div>
    </div>
  );
}

const Part = (props: { title: string; hint?: string; children: JSX.Element }) => (
  <section>
    <h3>{props.title}</h3>
    {props.children}
    <Show when={props.hint}>
      <span class="hint">{props.hint}</span>
    </Show>
  </section>
);
