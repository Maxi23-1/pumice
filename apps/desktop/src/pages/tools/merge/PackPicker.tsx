// Choose packs from an instance or from the disk.
import { createEffect, createMemo, createSignal, For, type JSX, onMount, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ResourcePackInfo } from "../../../api/types";
import { pickFiles, pickFolder } from "../../../lib/files";
import { t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { instances } from "../../../lib/state";
import { Badge, Button, Checkbox, Dialog, Empty, ErrorNote, Select, Skeleton, toastError, VirtualList } from "../../../ui/kit";
import { packName } from "./model";
import { PackPicture } from "./parts";

export function PackPicker(props: { one?: boolean; title?: string; instance?: string; mcVersion?: string | null; have?: string[]; note?: JSX.Element; onClose: () => void; onAdd: (paths: string[], instance?: string) => Promise<unknown> }) {
  const [inst, setInst] = createSignal(props.instance);
  const list = useQuery("content.list", () => (inst() ? { instance: inst()! } : false));
  const packs = createMemo(() => (list() ?? []).filter((x) => x.entry.kind === "resourcepack"));
  const [chosen, setChosen] = createSignal<string[]>([]);
  const [info, setInfo] = createSignal<Record<string, ResourcePackInfo | Error>>({});
  const file = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  createEffect(() => {
    inst();
    setChosen([]);
    setInfo({});
  });
  const have = (path: string) => (props.have ?? []).some((h) => h.toLowerCase() === path.toLowerCase());
  const toggle = (p: string) => setChosen((l) => (props.one ? [p] : l.includes(p) ? l.filter((x) => x !== p) : [...l, p]));
  const add = async (paths: string[], from?: string) => {
    await props.onAdd(paths, from);
    props.onClose();
  };
  const submit = async () => {
    const paths: string[] = [];
    for (const p of chosen()) {
      const i = info()[p];
      paths.push(i && !(i instanceof Error) ? i.path : (await call("respack.inspect", { path: file(p), instance: inst() })).path);
    }
    await add(paths, inst());
  };
  const browse = async () => {
    const paths = await pickFiles({ title: props.title ?? t("tools.merge.pickFiles"), extensions: ["zip"] });
    if (paths.length) await add(paths);
  };
  const browseFolder = async () => {
    const path = await pickFolder(t("tools.merge.pickFolder"));
    if (path) await add([path]);
  };

  function Row(p: { path: string; name: string }) {
    onMount(() => {
      const id = inst();
      if (info()[p.path]) return;
      call("respack.inspect", { path: file(p.path), instance: id, mcVersion: props.mcVersion })
        .catch((e: Error) => e)
        .then((r) => inst() === id && setInfo((m) => ({ ...m, [p.path]: r })));
    });
    const i = () => {
      const x = info()[p.path];
      return x && !(x instanceof Error) ? x : undefined;
    };
    const failed = () => info()[p.path] instanceof Error;
    const added = () => !!i() && have(i()!.path);
    const on = () => added() || chosen().includes(p.path);
    const usable = () => !failed() && !added() && (i()?.layout ?? "resource") === "resource";
    return (
      <div class="mg-pick" data-on={on() ? "" : undefined} data-off={usable() ? undefined : ""} role={props.one ? "button" : undefined} tabIndex={props.one && usable() ? 0 : undefined} aria-pressed={props.one ? on() : undefined} onKeyDown={(e) => props.one && e.key === "Enter" && usable() && toggle(p.path)} onDblClick={() => props.one && usable() && void submit().catch(toastError)} onClick={() => usable() && toggle(p.path)}>
        <Show when={!props.one}>
          <Checkbox checked={on()} label={packName(p.name)} onChange={() => usable() && toggle(p.path)} />
        </Show>
        <PackPicture url={i()?.iconUrl} size={44} />
        <div class="grow">
          <b class="truncate">{packName(p.name)}</b>
          <span class="muted truncate">
            <Show when={i()} fallback={failed() ? t("tools.merge.unreadable") : " "}>
              {(x) => (added() ? t("tools.merge.alreadyIn") : x().layout !== "resource" ? tx(x().warnings[0]?.text) : x().description.map((d) => d.text).join("").replace(/\n/g, " ") || t("tools.merge.files", { count: x().files }))}
            </Show>
          </span>
        </div>
        <Show when={i()?.resolution}>
          <Badge tip={t("tools.merge.resolutionTip")}>{t("tools.merge.resolution", { n: i()!.resolution! })}</Badge>
        </Show>
        <Show when={i()?.versions}>
          <Badge tone={i()!.compat && i()!.compat !== "compatible" ? "warn" : undefined}>{i()!.versions}</Badge>
        </Show>
      </div>
    );
  }

  return (
    <Dialog
      open
      width={680}
      title={props.title ?? t("tools.merge.addPacks")}
      onClose={props.onClose}
      footer={
        <>
          <div class="row gap-s" style={{ "margin-inline-end": "auto" }}>
            <Button icon="file-archive" onClick={browse}>
              {t("tools.merge.fromFiles")}
            </Button>
            <Button icon="folder-open" tip={t("tools.merge.pickFolder")} onClick={browseFolder} />
          </div>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!chosen().length} onClick={submit}>
            {props.one ? t("common.open") : chosen().length ? t("tools.merge.addCount", { count: chosen().length }) : t("common.add")}
          </Button>
        </>
      }
    >
      <div class="col">
        {props.note}
        <Select
          label={t("tools.merge.instance")}
          icon="box"
          value={inst()}
          onChange={setInst}
          options={instances().map((i) => ({ value: i.id, label: i.name, hint: i.mcVersion }))}
        />
        <div class="mg-picks">
          <Show when={!list.error()} fallback={<ErrorNote error={list.error()} retry={list.refetch} />}>
            <Show
              when={list()}
              fallback={
                <Show when={inst()} fallback={<Empty icon="file-archive" title={t("tools.merge.noInstances")} />}>
                  <For each={[1, 2, 3]}>{() => <Skeleton h="58px" r="12px" />}</For>
                </Show>
              }
            >
              <Show
                when={packs().length}
                fallback={
                  <Empty icon="package-open" title={t("tools.merge.noPacksHere")}>
                    {t("tools.merge.noPacksHint")}
                  </Empty>
                }
              >
                <VirtualList items={packs()} rowHeight={62}>
                  {(x) => <Row path={x.entry.path} name={x.entry.name} />}
                </VirtualList>
              </Show>
            </Show>
          </Show>
        </div>
      </div>
    </Dialog>
  );
}
