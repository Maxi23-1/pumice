// Which version of Rust Edition an instance plays, and the way back.
import { createSignal, For, Show } from "solid-js";
import type { HorizonBuild } from "../../../api/types";
import { date, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { gameOf, runTask, taskFor } from "../../../lib/state";
import { RustVersion } from "../../../shell/RustVersion";
import { LoaderIcon } from "../../../ui/loader-icon";
import { Button, Callout, ErrorNote, Skeleton, toast } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { useInst } from "../data";
import { dayOf } from "./model";
import "./rust.css";

export const buildName = (b: HorizonBuild) => t("rust.buildOf", { day: date(dayOf(b.date)) });

export default function Version() {
  const d = useInst();
  const s = d.rustState;
  const [pick, setPick] = createSignal<string | null>();
  const now = () => (s()?.follows === false ? (s()!.build?.id ?? "") : undefined);
  const wanted = () => (pick() === undefined ? now() : (pick() ?? undefined));
  const locked = () => !!taskFor(d.id) || !!gameOf(d.id);
  const news = useQuery("horizon.news", () => s()?.build && { build: s()!.build!.id });
  const choose = async (build: string | undefined) => {
    d.rustState.set(await runTask("horizon.choose", { instance: d.id, ...(build ? { build } : {}) }));
    setPick();
    toast({ tone: "ok", title: t("rust.versionChanged") });
  };
  return (
    <Show when={s()} fallback={<Show when={s.error()} fallback={<Skeleton h="280px" r="18px" />}><ErrorNote error={s.error()} retry={s.refetch} /></Show>}>
      <Group title={t("instance.versionNow")} bare>
        <div class="card ins-now-version" data-pad>
          <LoaderIcon name="horizon" size={34} />
          <div class="grow">
            <b>{t("rust.name")}</b>
            <div class="muted">{t("rust.byline")}</div>
            <Show when={s()!.build} fallback={<div class="muted">{t("rust.notYet")}</div>}>
              {(b) => (
                <div class="muted num">
                  {buildName(b())} · {b().number} · Minecraft {b().minecraft}
                </div>
              )}
            </Show>
          </div>
          <Show when={s()!.previous}>
            {(b) => (
              <Button icon="undo-2" disabled={locked()} tip={buildName(b())} onClick={() => choose(b().id)}>
                {t("rust.goBack")}
              </Button>
            )}
          </Show>
        </div>
      </Group>
      <Show when={s()!.heldBy.length}>
        <Callout
          tone="info"
          title={t("rust.heldTitle")}
          actions={
            <Button size="s" disabled={locked()} onClick={() => choose(undefined)}>
              {t("rust.updateAnyway")}
            </Button>
          }
        >
          {t("rust.heldBody", { mods: s()!.heldBy.join(", ") })}
        </Callout>
      </Show>
      <Show when={s()!.update}>
        {(b) => (
          <Callout tone="accent" icon="download" title={t("rust.updateReady", { build: buildName(b()) })}>
            {t("rust.updateReadyBody")}
          </Callout>
        )}
      </Show>
      <Show when={news()?.highlights.length}>
        <Group title={t("rust.news")} bare>
          <div class="card" data-pad>
            <ul class="rust-news">
              <For each={news()!.highlights}>{(h) => <li>{h}</li>}</For>
            </ul>
            <p class="muted">{t("rust.newsMore", { added: news()!.added, fixed: news()!.fixed })}</p>
          </div>
        </Group>
      </Show>
      <Group title={t("instance.changeVersionTitle")} hint={t("rust.changeHint")} bare>
        <div class="card col gap-l" data-pad>
          <RustVersion value={wanted()} onChange={(v) => setPick(v ?? null)} />
          <p class="muted">{t("instance.worldsWarn")}</p>
          <div>
            <Button tone="primary" icon="arrow-right" disabled={locked() || wanted() === now()} onClick={() => choose(wanted())}>
              {t("rust.useThis")}
            </Button>
          </div>
        </div>
      </Group>
    </Show>
  );
}
