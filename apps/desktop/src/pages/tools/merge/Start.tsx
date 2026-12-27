// The front page of the merger: what it does, where to start, and what was started before.
import { createSignal, For, Show } from "solid-js";
import { ApiError, call } from "../../../api/client";
import type { RespackProject } from "../../../api/types";
import { useFileDrop } from "../../../lib/files";
import { ago, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { instances } from "../../../lib/state";
import { toTrash } from "../../../lib/trash";
import { InstanceIcon } from "../../../ui/art";
import { Button, Callout, confirm, ErrorNote, Icon, MenuButton, openMenu, prompt, Skeleton, toast, toastError } from "../../../ui/kit";
import { ToolHead } from "../parts";
import { packName } from "./model";
import { PackFan } from "./parts";
import { PackPicker } from "./PackPicker";
import { MergeArt } from "./MergeArt";

const open = (id: string) => navigate(`/tools/merge/${encodeURIComponent(id)}`);
const iconOf = (p: RespackProject, i: number) => `/respack/${encodeURIComponent(p.id)}/${i}/pack.png?v=${p.sources![i]!.modifiedAt.toString(16)}`;

export function Start() {
  const projects = useQuery("respack.projects", () => ({}), { on: (e) => e.type === "custom" && e.topic === "respack.projects" });
  const [picking, setPicking] = createSignal<string | true>();
  const [busy, setBusy] = createSignal<string>();

  const newest = () => instances().find((i) => i.state === "ready") ?? instances()[0];
  const create = async (paths: string[], instance?: string) => {
    const inst = instances().find((i) => i.id === instance) ?? newest();
    const name = instance && inst ? t("tools.merge.mixOf", { name: inst.name }) : t("tools.merge.newName");
    const p = await call("respack.create", { name, target: inst ? { instance: inst.id } : { mcVersion: (await call("respack.formats"))[0]?.versions.at(-1) }, sources: paths });
    open(p.id);
  };
  const fromInstance = async (id: string) => {
    setBusy(id);
    try {
      const inst = instances().find((i) => i.id === id)!;
      const r = await call("respack.fromInstance", { instance: id, name: t("tools.merge.mixOf", { name: inst.name }) });
      if (r.skipped.length) toast({ tone: "info", title: t("tools.merge.skipped", { count: r.skipped.length }) });
      open(r.project.id);
    } catch (e) {
      // Nothing is selected in the game yet: choose by hand from what the instance has.
      if (e instanceof ApiError && e.code === "not_found") setPicking(id);
      else toastError(e);
    } finally {
      setBusy();
    }
  };
  const over = useFileDrop((paths) => void create(paths).catch(toastError));

  const remove = async (p: RespackProject) => {
    if (await confirm({ title: t("tools.merge.deleteTitle", { name: p.name }), body: t("tools.merge.deleteBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" })) await toTrash("respack.delete", { id: p.id });
  };
  const menu = (p: RespackProject) => [
    { label: t("common.open"), icon: "arrow-right" as const, onSelect: () => open(p.id) },
    {
      label: t("common.rename"),
      icon: "pencil" as const,
      onSelect: async () => {
        const name = await prompt({ title: t("common.rename"), label: t("shell.name"), value: p.name, confirm: t("common.rename") });
        if (name) await call("respack.update", { id: p.id, name });
      },
    },
    { separator: true as const },
    { label: t("common.delete"), icon: "trash-2" as const, tone: "danger" as const, onSelect: () => remove(p) },
  ];

  return (
    <>
      <ToolHead title={t("tools.merge.title")} hint={t("tools.merge.hint")} />
      <section class="mg-start card" data-over={over() ? "" : undefined}>
        <MergeArt />
        <div class="mg-start-text">
          <h2>{t("tools.merge.startTitle")}</h2>
          <ul>
            <For each={["pointOrder", "pointPick", "pointCombine"] as const}>
              {(k) => (
                <li>
                  <Icon name="check" />
                  {t(`tools.merge.${k}`)}
                </li>
              )}
            </For>
          </ul>
          <div class="row wrap gap-s">
            <Button tone="primary" size="l" icon="plus" onClick={() => void setPicking(true)}>
              {t("tools.merge.choosePacks")}
            </Button>
          </div>
        </div>
      </section>

      <Show when={projects.error()}>{(e) => <ErrorNote error={e()} retry={projects.refetch} />}</Show>
      <Show when={projects() === undefined && !projects.error()}>
        <section class="section">
          <Skeleton h="76px" r="18px" />
        </section>
      </Show>
      <Show when={projects()?.length}>
        <section class="section">
          <header>
            <h2>{t("tools.merge.projects")}</h2>
          </header>
          <div class="mg-projects">
            <For each={projects()}>
              {(p) => (
                <div class="card mg-project" data-hover onContextMenu={(e) => openMenu(e, menu(p))}>
                  <button type="button" class="tl-cover" aria-label={p.name} onClick={() => open(p.id)} />
                  <PackFan urls={(p.sources ?? []).map((_, i) => iconOf(p, i))} />
                  <div class="grow">
                    <b class="truncate">{p.name}</b>
                    <span class="muted truncate">
                      {[t("tools.merge.packs", { count: p.sources?.length ?? 0 }), p.target.mcVersion, ago(p.updatedAt)].filter(Boolean).join(" · ")}
                    </span>
                    <span class="muted truncate">{(p.sources ?? []).map((s) => packName(s.name)).join(", ")}</span>
                  </div>
                  <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(p)} />
                </div>
              )}
            </For>
          </div>
        </section>
      </Show>

      <Show when={instances().length}>
        <section class="section">
          <header>
            <h2>{t("tools.merge.fromInstance")}</h2>
            <span class="muted">{t("tools.merge.fromInstanceHint")}</span>
          </header>
          <div class="mg-instances">
            <For each={instances()}>
              {(i) => (
                <button type="button" class="chip mg-instance" disabled={!!busy()} aria-busy={busy() === i.id} onClick={() => void fromInstance(i.id)}>
                  <InstanceIcon instance={i} size={28} />
                  <span class="truncate">{i.name}</span>
                  <span class="muted">{i.mcVersion}</span>
                </button>
              )}
            </For>
          </div>
        </section>
      </Show>
      <Show when={picking()}>
        {(p) => (
          <PackPicker
            instance={typeof p() === "string" ? (p() as string) : newest()?.id}
            note={
              typeof p() === "string" ? (
                <Callout tone="info">{t("tools.merge.noneSelected")}</Callout>
              ) : undefined
            }
            onClose={() => setPicking()}
            onAdd={(paths, inst) => create(paths, inst)}
          />
        )}
      </Show>
    </>
  );
}
