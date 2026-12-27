// Everything the launcher remembers about playing: where it is, how to take it along and how to delete it.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { StatsDeleteParams } from "../../api/types";
import { t } from "../../lib/i18n";
import { Button, Callout, confirm, Dialog, Select, toast } from "../../ui/kit";
import { download } from "../wardrobe/pixels";
import type { Run } from "./data";

export async function exportHistory(format: "json" | "csv") {
  // The generated type of this method lost its `format`.
  const r = await call("stats.export", { format } as never);
  download(r.data, r.fileName, format === "json" ? "application/json" : "text/csv");
  toast({ tone: "ok", title: t("insights.exported", { count: r.count }) });
}

const AGES = [12, 6, 3] as const;

export function DataDialog(props: { runs: Run[]; nameOf: (id: string) => string; onClose: () => void; onDone: () => void }) {
  const [what, setWhat] = createSignal<string>(`age:${AGES[0]}`);
  const before = (months: number) => {
    const d = new Date();
    d.setMonth(d.getMonth() - months);
    return d.getTime();
  };
  const request = createMemo<{ params: StatsDeleteParams; count: number }>(() => {
    const [kind, id] = [what().split(":")[0]!, what().slice(what().indexOf(":") + 1)];
    if (kind === "age") return { params: { before: before(Number(id)) }, count: props.runs.filter((r) => r.startedAt < before(Number(id))).length };
    if (kind === "instance") return { params: { instance: id }, count: props.runs.filter((r) => r.instance === id).length };
    return { params: { all: true }, count: props.runs.length };
  });
  const ids = () => [...new Set(props.runs.map((r) => r.instance))];
  const remove = async () => {
    const { params, count } = request();
    const yes = await confirm({ title: t("insights.deleteTitle", { count }), body: t("insights.deleteBody"), confirm: t("common.delete"), tone: "danger", icon: "trash-2" });
    if (!yes) return;
    const r = await call("stats.delete", params);
    toast({ tone: "ok", title: t("insights.deleted", { count: r.deleted }) });
    props.onDone();
    props.onClose();
  };
  return (
    <Dialog open width={560} title={t("insights.yourData")} onClose={props.onClose} footer={<Button onClick={props.onClose}>{t("common.done")}</Button>}>
      <div class="col in-data">
        <Callout icon="shield-check" tone="ok" title={t("insights.privacyTitle")}>
          {t("insights.privacyBody")}
        </Callout>
        <section>
          <h3>{t("insights.takeAlong")}</h3>
          <p class="muted">{t("insights.takeAlongBody")}</p>
          <div class="row gap-s wrap">
            <For each={["csv", "json"] as const}>
              {(f) => (
                <Button icon="download" onClick={() => exportHistory(f)}>
                  {t(`insights.export_${f}`)}
                </Button>
              )}
            </For>
          </div>
        </section>
        <section>
          <h3>{t("insights.deleteHistory")}</h3>
          <p class="muted">{t("insights.deleteHistoryBody")}</p>
          <div class="row gap-s">
            <Select
              label={t("insights.deleteHistory")}
              value={what()}
              onChange={setWhat}
              style={{ flex: "1" }}
              options={[
                ...AGES.map((m) => ({ value: `age:${m}`, label: t("insights.olderThan", { count: m }) })),
                { value: "all:", label: t("insights.everything") },
                ...ids().map((id) => ({ value: `instance:${id}`, label: props.nameOf(id), group: t("insights.oneInstance") })),
              ]}
            />
            <Button tone="danger" icon="trash-2" disabled={!request().count} onClick={remove}>
              {t("common.delete")}
            </Button>
          </div>
          <Show when={request().count} fallback={<p class="hint">{t("insights.nothingToDelete")}</p>}>
            <p class="hint">{t("insights.wouldDelete", { count: request().count })}</p>
          </Show>
        </section>
      </div>
    </Dialog>
  );
}
