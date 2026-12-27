// Where the time goes while the game starts.
import { createMemo, createSignal, For, Show } from "solid-js";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Badge, Skeleton } from "../../../ui/kit";
import { useInst } from "../data";
import { EntryIcon, Section } from "../parts";
import { runEnded, seconds } from "./format";

const FEW = 6;

export function Startup() {
  const d = useInst();
  const report = useQuery("perf.startup", () => ({ instance: d.id }), { on: runEnded(d.id) });
  const [all, setAll] = createSignal(false);
  const icons = createMemo(() => new Map(d.content()?.flatMap((c) => (c.entry.modIds ?? []).map((m) => [m, c.iconUrl] as const))));
  // Neighbouring steps that nobody would tell apart are one.
  const stages = createMemo(() => {
    const as: Record<string, string> = { jvm: "java", loaderDiscovery: "loader", transform: "loader", registries: "mods", window: "window", resourceReload: "resources", textureStitching: "resources", soundEngine: "resources", menu: "resources" };
    const sum = new Map<string, number>();
    for (const s of report()?.stages ?? []) sum.set(as[s.stage]!, (sum.get(as[s.stage]!) ?? 0) + s.ms);
    return [...sum].map(([id, ms]) => ({ id, ms }));
  });
  const shown = () => (all() ? report()!.mods : report()!.mods.slice(0, FEW));
  const guessed = () => report()!.mods.some((m) => m.confidence !== "measured");
  return (
    <Show when={!report.error()}>
      <Section title={t("lab.startTitle")} end={<Show when={report()}>{(r) => <span class="muted num">{r().complete ? seconds(r().totalMs) : t("lab.notComplete")}</span>}</Show>}>
        <Show when={report()} fallback={<Skeleton h="200px" r="18px" />}>
          {(r) => (
            <div class="card pf-start">
              <div class="pf-stages" aria-hidden="true">
                <For each={stages()}>{(s) => <i data-stage={s.id} style={{ "flex-grow": s.ms }} />}</For>
              </div>
              <ul class="pf-legend">
                <For each={stages()}>
                  {(s) => (
                    <li>
                      <i data-stage={s.id} />
                      <span class="grow">{t(`lab.stage_${s.id}`)}</span>
                      <b class="num">{seconds(s.ms)}</b>
                    </li>
                  )}
                </For>
              </ul>
              <Show when={r().mods.length}>
                <div class="pf-mods-head">
                  <h3>{t("lab.slowMods")}</h3>
                  <Show when={guessed()}>
                    <p class="muted">{t("lab.guessNote")}</p>
                  </Show>
                </div>
                <ol class="pf-mods">
                  <For each={shown()}>
                    {(m) => (
                      <li>
                        <EntryIcon url={icons().get(m.modId)} name={m.name} size={30} />
                        <span class="truncate">{m.name}</span>
                        <span class="progress">
                          <i style={{ transform: `scaleX(${m.ms / r().mods[0]!.ms})` }} />
                        </span>
                        <span class="num">
                          {m.confidence === "measured" ? "" : "~ "}
                          {seconds(m.ms)}
                        </span>
                        <Badge tone={m.confidence === "measured" ? "ok" : undefined} tip={t(`lab.conf_${m.confidence}Tip`)}>
                          {t(`lab.conf_${m.confidence}`)}
                        </Badge>
                      </li>
                    )}
                  </For>
                </ol>
                <Show when={r().mods.length > FEW}>
                  <button type="button" class="ins-link" onClick={() => setAll(!all())}>
                    {all() ? t("common.hide") : t("lab.showAll", { count: r().mods.length })}
                  </button>
                </Show>
              </Show>
            </div>
          )}
        </Show>
      </Section>
    </Show>
  );
}
