// The short way: what will happen, the few pictures people care about most, and one button.
import { createSignal, For, type JSX, Show } from "solid-js";
import { t } from "../../../lib/i18n";
import { instanceById, instances } from "../../../lib/state";
import { Button, Icon, Select } from "../../../ui/kit";
import type { Merge } from "./model";
import { PackFan } from "./parts";

const SAMPLES = 6;

export function Easy(props: { merge: Merge; tile: (index: number) => JSX.Element; onAdd: () => void; onCustomise: (tab: "files" | "notes") => void; onBuild: (to: { instance?: string }) => void }) {
  const m = props.merge;
  const p = () => m.project()!;
  const [inst, setInst] = createSignal(instanceById(p().instance)?.id ?? instances().find((i) => i.mcVersion === p().target.mcVersion)?.id);
  const count = () => p().sources?.length ?? 0;
  const conflicts = () => m.plan()?.totals.conflicts ?? 0;
  const serious = () => (m.plan()?.warnings ?? []).filter((w) => w.severity !== "info").length;
  // The samples are the first conflicts of the whole mix, so the filters of the long way are off.
  m.setFilter({ view: "conflict", category: undefined, text: "", source: undefined });
  return (
    <div class="card mg-easy" data-part="merge-easy">
      <header>
        <PackFan urls={(m.plan()?.sources ?? []).slice(0, 4).map((s) => s.iconUrl ?? undefined)} />
        <div class="grow">
          <h2>{t(count() < 2 ? "tools.merge.easyOne" : "tools.merge.easyTitle", { count: count() })}</h2>
          <p>{t(count() < 2 ? "tools.merge.easyOneHint" : conflicts() ? "tools.merge.easyConflicts" : "tools.merge.easyPeace", { count: conflicts() })}</p>
        </div>
        <Show when={count() < 2}>
          <Button tone="primary" icon="plus" onClick={props.onAdd}>
            {t("tools.merge.addPacks")}
          </Button>
        </Show>
      </header>
      <Show when={count() > 1}>
        <Show when={conflicts() || !m.plan()}>
          <div class="mg-samples">
            <For each={Array.from({ length: m.plan() ? Math.min(SAMPLES, conflicts()) : SAMPLES }, (_, i) => i)}>{(i) => props.tile(i)}</For>
          </div>
        </Show>
        <div class="row wrap gap-s mg-easy-links">
          <Button tone="ghost" icon="sliders-horizontal" onClick={() => props.onCustomise("files")}>
            {t(conflicts() > SAMPLES ? "tools.merge.customiseAll" : "tools.merge.customise", { count: conflicts() })}
          </Button>
          <Show when={serious()}>
            <Button tone="ghost" icon="triangle-alert" onClick={() => props.onCustomise("notes")}>
              {t("tools.merge.easyNotes", { count: serious() })}
            </Button>
          </Show>
        </div>
        <Show when={instances().length}>
          <div class="mg-easy-where">
            <span class="grow">{t("tools.merge.easyWhere")}</span>
            <Select label={t("tools.merge.easyWhere")} icon="box" value={inst()} placeholder={t("tools.merge.instance")} onChange={setInst} options={instances().map((i) => ({ value: i.id, label: i.name, hint: i.mcVersion }))} searchable />
          </div>
        </Show>
        <footer>
          <Button tone="primary" size="l" icon="check" disabled={!inst() || m.working() || !m.plan()} onClick={() => props.onBuild({ instance: inst() })}>
            {t("tools.merge.easyGo")}
          </Button>
          <Button size="l" icon="file-archive" disabled={m.working() || !m.plan()} onClick={() => props.onBuild({})}>
            {t("tools.merge.easyFile")}
          </Button>
        </footer>
        <p class="hint mg-easy-safe">
          <Icon name="undo-2" size={15} />
          {t("tools.merge.easySafe")}
        </p>
      </Show>
    </div>
  );
}
