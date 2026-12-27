// The front page of the texture pack editor: start a pack, open one, go on with one.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { StudioDraftInfo } from "../../../api/types";
import { useFileDrop } from "../../../lib/files";
import { ago, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { query, setQuery } from "../../../lib/router";
import { instanceById, instances } from "../../../lib/state";
import { toTrash } from "../../../lib/trash";
import { Button, confirm, Dialog, ErrorNote, type MenuEntry, MenuButton, openMenu, prompt, Select, Skeleton, TextField, toastError } from "../../../ui/kit";
import { PackPicker } from "../merge/PackPicker";
import { PackPicture } from "../merge/parts";
import { ToolHead } from "../parts";
import { PaintArt } from "./PaintArt";
import { editCopy, open, touched } from "./model";
import { InstallDialog, saveZip } from "./InstallDialog";

export function useVersions(now?: () => string | undefined) {
  const formats = useQuery("respack.formats");
  return createMemo(() => {
    const mine = [...new Set(instances().map((i) => i.mcVersion))];
    const all = (formats() ?? []).flatMap((f) => [...f.versions].reverse());
    const extra = now?.();
    const first = [...(extra && !mine.includes(extra) ? [extra] : []), ...mine];
    return [
      ...first.map((v) => ({ value: v, label: v, hint: instances().find((i) => i.mcVersion === v)?.name, group: t("tools.tex.yourVersions") })),
      ...all.filter((v) => !first.includes(v)).map((v) => ({ value: v, label: v, group: t("tools.tex.allVersions") })),
    ];
  });
}

export function Home() {
  const list = useQuery("studio.list", () => ({}), { on: touched });
  // `?new=1&instance=...` comes from the resource packs of an instance.
  const [making, setMaking] = createSignal(query().has("new"));
  const [picking, setPicking] = createSignal(false);
  const [installing, setInstalling] = createSignal<StudioDraftInfo>();
  const over = useFileDrop((paths) => void editCopy(paths[0]!, { mcVersion: instances()[0]?.mcVersion }).catch(toastError));
  const menu = (d: StudioDraftInfo): MenuEntry[] => [
    { label: t("common.open"), icon: "arrow-right", onSelect: () => open(d.id) },
    { label: t("tools.tex.install"), icon: "box", onSelect: () => void setInstalling(d) },
    { label: t("tools.tex.saveZip"), icon: "file-archive", onSelect: () => saveZip(d) },
    {
      label: t("common.rename"),
      icon: "pencil",
      onSelect: async () => {
        const name = await prompt({ title: t("common.rename"), label: t("shell.name"), value: d.name, confirm: t("common.rename") });
        if (name) await call("studio.update", { id: d.id, name });
      },
    },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => remove(d) },
  ];
  return (
    <>
      <ToolHead title={t("tools.tex.title")} hint={t("tools.tex.hint")} />
      <section class="card tx-start" data-over={over() ? "" : undefined}>
        <PaintArt />
        <div class="tx-start-text">
          <h2>{t("tools.tex.startTitle")}</h2>
          <p>{t("tools.tex.startBody")}</p>
          <div class="row wrap gap-s">
            <Button tone="primary" size="l" icon="plus" onClick={() => void setMaking(true)}>
              {t("tools.tex.create")}
            </Button>
            <Button size="l" icon="folder-open" onClick={() => void setPicking(true)}>
              {t("tools.tex.openPack")}
            </Button>
          </div>
        </div>
      </section>
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show when={list() === undefined && !list.error()}>
        <section class="section">
          <Skeleton h="76px" r="18px" />
        </section>
      </Show>
      <Show when={list()?.length}>
        <section class="section">
          <header>
            <h2>{t("tools.tex.yours")}</h2>
          </header>
          <div class="mg-projects">
            <For each={list()}>
              {(d) => (
                <div class="card mg-project" data-hover onContextMenu={(e) => openMenu(e, menu(d))}>
                  <button type="button" class="tl-cover" aria-label={d.name} onClick={() => open(d.id)} />
                  <PackPicture url={d.iconUrl} size={52} />
                  <div class="grow">
                    <b class="truncate">{d.name}</b>
                    <span class="muted truncate">{[d.mcVersion, t("tools.tex.changes", { count: d.changes }), ago(d.updatedAt)].join(" · ")}</span>
                    <span class="muted truncate">{d.description}</span>
                  </div>
                  <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(d)} />
                </div>
              )}
            </For>
          </div>
        </section>
      </Show>
      <Show when={making()}>
        <CreateDialog
          instance={query().get("instance") ?? undefined}
          onClose={() => {
            setMaking(false);
            setQuery({ new: null, instance: null });
          }}
        />
      </Show>
      <Show when={picking()}>
        <PackPicker
          one
          title={t("tools.tex.openPack")}
          instance={instances().find((i) => i.state === "ready")?.id ?? instances()[0]?.id}
          onClose={() => setPicking(false)}
          onAdd={(paths, instance) => editCopy(instance ? paths[0]!.replace(/\\/g, "/").split("/").pop()! : paths[0]!, { instance, mcVersion: instance ? undefined : instances()[0]?.mcVersion })}
        />
      </Show>
      <Show when={installing()}>{(d) => <InstallDialog draft={d()} onClose={() => setInstalling()} />}</Show>
    </>
  );

  async function remove(d: StudioDraftInfo) {
    if (await confirm({ title: t("tools.tex.deleteTitle", { name: d.name }), body: t("tools.tex.deleteBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" })) await toTrash("studio.delete", { id: d.id });
  }
}

function CreateDialog(props: { instance?: string; onClose: () => void }) {
  const inst = () => instanceById(props.instance);
  const first = () => inst() ?? instances().find((i) => i.state === "ready") ?? instances()[0];
  const versions = useVersions();
  const [name, setName] = createSignal("");
  const [about, setAbout] = createSignal("");
  const [version, setVersion] = createSignal(first()?.mcVersion);
  const chosen = () => version() ?? versions()[0]?.value;
  const go = async () => {
    try {
      const d = await call("studio.create", { name: name().trim() || t("tools.tex.newName"), description: about().trim() || t("tools.tex.newAbout"), mcVersion: chosen(), instance: inst()?.id ?? instances().find((i) => i.mcVersion === chosen())?.id });
      open(d.id);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Dialog
      open
      width={460}
      title={t("tools.tex.create")}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="plus" disabled={!chosen()} onClick={go}>
            {t("tools.tex.createGo")}
          </Button>
        </>
      }
    >
      <form class="col gap-l" onSubmit={(e) => (e.preventDefault(), void go())}>
        <div class="label">
          <span>{t("shell.name")}</span>
          <TextField value={name()} onInput={setName} placeholder={t("tools.tex.newName")} aria-label={t("shell.name")} maxLength={60} autofocus />
        </div>
        <div class="label">
          <span>{t("tools.tex.about")}</span>
          <TextField value={about()} onInput={setAbout} placeholder={t("tools.tex.newAbout")} aria-label={t("tools.tex.about")} maxLength={120} />
        </div>
        <div class="label">
          <span>{t("tools.tex.version")}</span>
          <Select label={t("tools.tex.version")} icon="box" value={chosen()} onChange={setVersion} options={versions()} searchable />
          <span class="hint">{t("tools.tex.versionHint")}</span>
        </div>
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

