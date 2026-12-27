import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { Datapack } from "../../api/types";
import { pickFile, useFileDrop } from "../../lib/files";
import { bytes, sayError, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { toTrash } from "../../lib/trash";
import { Button, confirm, Empty, ErrorNote, Icon, Skeleton, Switch, toastError } from "../../ui/kit";
import { pretty } from "./shared";
import type { TabProps } from "./World";

export default function Packs(props: TabProps) {
  const at = () => ({ instance: props.world.instance, world: props.world.folder });
  const list = useQuery("worlds.datapacks", at, { on: (e) => e.type === "worldsChanged" && e.instance === props.world.instance });
  const files = createMemo(() => (list() ?? []).filter((p) => p.id.startsWith("file/")));
  const builtin = createMemo(() => (list() ?? []).filter((p) => !p.id.startsWith("file/")));
  const [open, setOpen] = createSignal(false);
  const off = () => props.world.open;
  const add = async (source: string | undefined) => {
    if (source) list.set(await call("worlds.addDatapack", { ...at(), source }));
  };
  const over = useFileDrop((paths) => void (async () => { for (const p of paths) await add(p); })().catch(toastError));
  const toggle = async (p: Datapack, enabled: boolean) => list.set(await call("worlds.toggleDatapack", { ...at(), id: p.id, enabled }));
  const remove = async (p: Datapack) => {
    if (await confirm({ title: t("worlds.packRemoveTitle", { name: nameOf(p) }), body: t("worlds.packRemoveBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" })) {
      const gone = await toTrash<Datapack[]>("worlds.removeDatapack", { ...at(), id: p.id });
      if (gone) list.set(gone.result);
    }
  };
  // The game stores the order as a plain list in level.dat, so moving a pack rewrites that list.
  const move = async (p: Datapack, by: -1 | 1) => {
    const on = (list() ?? []).filter((x) => x.enabled);
    const mine = on.filter((x) => x.id.startsWith("file/"));
    const other = mine[mine.indexOf(p) + by];
    if (!other) return;
    const ids = on.map((x) => x.id);
    const [a, b] = [ids.indexOf(p.id), ids.indexOf(other.id)];
    [ids[a], ids[b]] = [ids[b]!, ids[a]!];
    await call("nbt.apply", { ...at(), edits: [{ op: "set", path: "Data.DataPacks.Enabled", value: { type: "list", value: ids.map((value) => ({ type: "string", value })) } }] });
  };
  const discover = () => navigate(`/discover?kind=datapack&instance=${encodeURIComponent(at().instance)}&world=${encodeURIComponent(at().world)}`);
  const Row = (row: { pack: Datapack; movable?: boolean }) => {
    const p = row.pack;
    const on = () => files().filter((x) => x.enabled);
    return (
      <div class="list-row" data-off={p.enabled ? undefined : ""}>
        <span class="tile-icon wd-packicon">
          <Icon name={p.problem ? "triangle-alert" : "package"} />
        </span>
        <div class="grow">
          <b class="truncate" style={{ display: "block" }}>
            {nameOf(p)}
          </b>
          <span class="muted wl-small clamp-2" classList={{ "wd-bad": !!p.problem }}>
            {(p.problem && sayError(p.problem)) ?? [p.meta?.description, p.size == null ? "" : bytes(p.size)].filter(Boolean).join(" · ")}
          </span>
        </div>
        <Show when={row.movable && p.enabled && on().length > 1}>
          <Button size="s" tone="ghost" icon="chevron-up" tip={t("worlds.packUp")} disabled={off() || on()[0] === p} onClick={() => move(p, -1)} />
          <Button size="s" tone="ghost" icon="chevron-down" tip={t("worlds.packDown")} disabled={off() || on().at(-1) === p} onClick={() => move(p, 1)} />
        </Show>
        <Show when={p.id.startsWith("file/")}>
          <Button size="s" tone="ghost" icon="trash-2" tip={t("common.remove")} disabled={off()} onClick={() => remove(p)} />
        </Show>
        <Switch checked={p.enabled} label={nameOf(p)} disabled={off() || p.id === "vanilla"} onChange={(v) => toggle(p, v)} />
      </div>
    );
  };
  return (
    <div class="col gap-l wl" data-over={over() ? "" : undefined}>
      <div class="row wrap">
        <div class="grow">
          <h2 class="wd-h2">{t("worlds.packsTitle")}</h2>
          <p class="hint">{t("worlds.packsHint")}</p>
        </div>
        <Button icon="file-plus" disabled={off()} onClick={async () => add(await pickFile({ title: t("worlds.packPick"), extensions: ["zip"] }))}>
          {t("worlds.packAdd")}
        </Button>
        <Button tone="soft" icon="compass" onClick={discover}>
          {t("worlds.packFind")}
        </Button>
      </div>
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show when={list()} fallback={<Show when={!list.error()}><Skeleton h="160px" r="var(--p-radius-l)" /></Show>}>
        <Show when={files().length} fallback={<Empty icon="package" title={t("worlds.noPacks")}>{t("worlds.noPacksBody")}</Empty>}>
          <div class="list">
            <For each={files()}>{(p) => <Row pack={p} movable />}</For>
          </div>
          <Show when={files().filter((p) => p.enabled).length > 1}>
            <p class="hint">{t("worlds.packOrder")}</p>
          </Show>
        </Show>
        <Show when={builtin().length}>
          <button type="button" class="wl-lost" aria-expanded={open()} onClick={() => setOpen(!open())}>
            <Icon name={open() ? "chevron-down" : "chevron-right"} size={17} />
            {t("worlds.packsBuiltin", { count: builtin().length })}
          </button>
          <Show when={open()}>
            <div class="list">
              <For each={builtin()}>{(p) => <Row pack={p} />}</For>
            </div>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

const nameOf = (p: Datapack) => (p.id === "vanilla" ? "Minecraft" : p.id.startsWith("file/") ? p.id.slice(5).replace(/\.zip$/i, "") : pretty(p.id.replace(/^(mod|builtin)\//, "").replace(/[/:]/g, " ")));
