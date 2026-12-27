// Where the disk space goes, and what can be freed without losing anything.
import { createMemo, createResource, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { DiskUsage } from "../../../api/types";
import { bytes, t } from "../../../lib/i18n";
import { useQuery, useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { instanceById, instances } from "../../../lib/state";
import { InstanceIcon } from "../../../ui/art";
import { Button, confirm, ErrorNote, Skeleton, toast } from "../../../ui/kit";
import { raw, task } from "../api";
import { ToolHead } from "../parts";
import { type Areas, sizes, StorageBar } from "./StorageBar";

interface Runtime {
  path: string;
  version: string;
  major: number;
  managed: boolean;
}
interface Pruned {
  snapshots: Record<string, number>;
  freed: { objects: number; bytes: number };
}

export default function Storage() {
  const areas = useQuery("app.storage");
  const total = () => (areas() ?? []).reduce((n, a) => n + a.bytes, 0);
  const freed = (n: number) => toast({ tone: "ok", title: n ? t("tools.storage.freed", { size: bytes(n) }) : t("tools.storage.nothing") });

  return (
    <>
      <ToolHead title={t("tools.storage.title")} hint={t("tools.storage.hint")} end={<Button icon="folder-open" onClick={() => call("app.openDataFolder")}>{t("common.openFolder")}</Button>} />
      <Show when={areas.error()}>{(e) => <ErrorNote error={e()} retry={areas.refetch} />}</Show>
      <Show when={areas()} fallback={<Show when={!areas.error()}><Skeleton h="180px" r="18px" /></Show>}>
        {(a) => (
          <section class="card" data-pad>
            <div class="ts-total num">{bytes(total())}</div>
            <StorageBar areas={a()} big />
            <ul class="ts-legend">
              <For each={sizes(a()).filter((p) => p.bytes)}>
                {(p) => (
                  <li>
                    <i data-area={p.id} />
                    <div>
                      <b>{t(`tools.storage.area_${p.id}`)}</b> <span class="num">{bytes(p.bytes)}</span>
                      <p>{t(`tools.storage.about_${p.id}`)}</p>
                    </div>
                  </li>
                )}
              </For>
            </ul>
          </section>
        )}
      </Show>
      <Clean areas={areas()} onDone={(n) => (freed(n), void areas.refetch())} />
      <Show when={instances().length}>
        <Instances />
      </Show>
    </>
  );
}

function Clean(props: { areas?: Areas; onDone: (bytes: number) => void }) {
  const cache = () => sizes(props.areas ?? []).find((p) => p.id === "cache")!.bytes;
  const runtimes = useRaw<Runtime[]>("java.list");
  // Answers only in cores that keep a history.
  const keeps = useRaw<object>("timeline.usage", () => instances()[0] && { instance: instances()[0]!.id });
  const managed = () => (runtimes() ?? []).filter((r) => r.managed);
  const clear = async () => {
    const r = await call("app.clearCache");
    props.onDone(r.bytes);
  };
  const history = async () => {
    const plan = await task<Pruned>("timeline.prune", { dryRun: true });
    if (!plan.freed.bytes && !Object.keys(plan.snapshots).length) return props.onDone(0);
    const count = Object.values(plan.snapshots).reduce((a, b) => a + b, 0);
    const yes = await confirm({ title: t("tools.storage.historyTitle"), body: t("tools.storage.historyBody", { count, size: bytes(plan.freed.bytes) }), confirm: t("tools.storage.clean"), tone: "danger", icon: "trash-2" });
    if (yes) props.onDone((await task<Pruned>("timeline.prune", {})).freed.bytes);
  };
  const removeJava = async (r: Runtime) => {
    if (!(await confirm({ title: t("tools.storage.javaTitle", { n: r.major }), body: t("tools.storage.javaBody"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" }))) return;
    await raw("java.remove", { path: r.path });
    await runtimes.refetch();
    toast({ tone: "ok", title: t("tools.storage.javaGone", { n: r.major }) });
  };
  return (
    <section class="section">
      <header>
        <h2>{t("tools.storage.cleanTitle")}</h2>
      </header>
      <div class="list">
        <div class="list-row ts-row">
          <div class="grow">
            <b>{t("tools.storage.area_cache")}</b>
            <p>{t("tools.storage.cacheHint")}</p>
          </div>
          <span class="muted num">{props.areas ? bytes(cache()) : ""}</span>
          <Button disabled={!cache()} onClick={clear}>
            {t("tools.storage.clean")}
          </Button>
        </div>
        <Show when={keeps()}>
          <div class="list-row ts-row">
            <div class="grow">
              <b>{t("tools.storage.history")}</b>
              <p>{t("tools.storage.historyHint")}</p>
            </div>
            <Button onClick={history}>{t("tools.storage.check")}</Button>
          </div>
        </Show>
        <For each={managed()}>
          {(r) => (
            <div class="list-row ts-row">
              <div class="grow">
                <b>Java {r.major}</b>
                <p>{t("tools.storage.javaHint")}</p>
              </div>
              <Button onClick={() => removeJava(r)}>{t("common.remove")}</Button>
            </div>
          )}
        </For>
      </div>
    </section>
  );
}

function Instances() {
  const [all, setAll] = createSignal(false);
  // Measured one after another: a disk does not get faster by asking for everything at once.
  const [found, setFound] = createSignal<Record<string, DiskUsage>>({});
  const [measured] = createResource(
    () => instances().map((i) => i.id).sort().join("\n"),
    async (ids) => {
      for (const id of ids.split("\n")) {
        const u = await call("instances.diskUsage", { id }).catch(() => undefined);
        if (u) setFound((f) => ({ ...f, [id]: u }));
      }
      return true;
    },
  );
  const size = (id: string) => found()[id]?.folders.reduce((n, f) => n + f.bytes, 0) ?? 0;
  const rows = createMemo(() =>
    Object.keys(found())
      .filter((id) => instanceById(id))
      .sort((a, b) => size(b) - size(a)),
  );
  const biggest = () => Math.max(1, size(rows()[0] ?? ""));
  const shown = () => (all() ? rows() : rows().slice(0, 8));
  const inside = (id: string) =>
    [...found()[id]!.folders]
      .sort((a, b) => b.bytes - a.bytes)
      .filter((f) => f.bytes)
      .slice(0, 3)
      .map((f) => `${folderName(f.name)} ${bytes(f.bytes)}`)
      .join(" · ");
  return (
    <section class="section" aria-busy={measured.loading}>
      <header>
        <h2>{t("tools.storage.byInstance")}</h2>
        <Show when={measured.loading}>
          <span class="muted">{t("tools.storage.measuring")}</span>
        </Show>
      </header>
      <div class="list">
        <For each={shown()}>
          {(id) => (
            <button type="button" class="list-row ts-row" data-hover onClick={() => navigate(`/instance/${encodeURIComponent(id)}`)}>
              <InstanceIcon instance={instanceById(id)!} size={36} />
              <span class="ts-inst">
                <b class="truncate">{instanceById(id)!.name}</b>
                <span class="muted truncate">{inside(id) || t("tools.storage.empty")}</span>
              </span>
              <span class="ts-meter" aria-hidden="true">
                <i style={{ transform: `scaleX(${size(id) / biggest()})` }} />
              </span>
              <span class="num ts-size">{bytes(size(id))}</span>
            </button>
          )}
        </For>
      </div>
      <Show when={rows().length > 8 && !all()}>
        <Button tone="ghost" class="ts-all" onClick={() => void setAll(true)}>
          {t("tools.storage.showAll", { count: rows().length })}
        </Button>
      </Show>
    </section>
  );
}

const FOLDERS = ["mods", "saves", "resourcepacks", "shaderpacks", "screenshots", "logs", "config"];
const folderName = (n: string) => (FOLDERS.includes(n) ? t(`tools.storage.folder_${n}`) : n);

