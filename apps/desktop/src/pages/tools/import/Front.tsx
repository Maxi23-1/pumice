import { createSignal, For, Show } from "solid-js";
import { ago, t, tx } from "../../../lib/i18n";
import { pickFile, pickFolder, useFileDrop } from "../../../lib/files";
import { useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { ApiError } from "../../../api/client";
import { Button, Callout, confirm, Empty, ErrorNote, Icon, Skeleton, TextField, toast } from "../../../ui/kit";
import { type FoundLauncher, importPath, type ImportRecord, isMissing, raw } from "../api";
import { ToolHead } from "../parts";

export const chooseFrom = (l: { launcher: string; path: string }) => navigate(`/tools/import?from=${encodeURIComponent(l.launcher)}&root=${encodeURIComponent(l.path)}`);

export function Front() {
  const launchers = useRaw<FoundLauncher[]>("importers.detect");
  const past = useRaw<ImportRecord[]>("importers.history", () => ({}), { on: ["instancesChanged"] });
  const [text, setText] = createSignal("");
  const openFile = (path?: string) => path && navigate(`/tools/import?path=${encodeURIComponent(path)}`);
  const over = useFileDrop((paths) => openFile(paths[0]));
  const nameOf = (id: string) => launchers()?.find((l) => l.launcher === id)?.name ?? t("tools.import.anotherLauncher");

  const elsewhere = async () => {
    const path = await pickFolder(t("tools.import.pickFolder"));
    if (!path) return;
    const list = await raw<FoundLauncher[]>("importers.detect", { path });
    if (list[0]) chooseFrom(list[0]);
    else toast({ tone: "info", title: t("tools.import.notALauncher"), body: t("tools.import.notALauncherHint") });
  };
  const undo = async (r: ImportRecord) => {
    if (!(await confirm({ title: t("tools.import.undoTitle"), body: t("tools.import.undoBody", { names: r.instances.map((i) => i.name).join(", ") }), confirm: t("shell.moveToTrash"), tone: "danger", icon: "undo-2" }))) return;
    try {
      await raw("importers.undo", { id: r.id });
    } catch (e) {
      // Some were played since: that needs a second, clearer yes.
      if (!(e instanceof ApiError) || !e.message.startsWith("These instances were used")) throw e;
      if (!(await confirm({ title: t("tools.import.forceTitle"), body: t("tools.import.forceBody"), confirm: t("tools.import.force"), tone: "danger", icon: "triangle-alert" }))) return;
      await raw("importers.undo", { id: r.id, force: true });
    }
    await past.refetch();
    toast({ tone: "ok", title: t("tools.import.undone") });
  };

  return (
    <>
      <ToolHead title={t("tools.import.title")} hint={t("tools.import.hint")} />
      <section class="card ti-open" data-over={over() ? "" : undefined}>
        <form
          class="row"
          onSubmit={(e) => {
            e.preventDefault();
            if (text().trim()) navigate(importPath(text()));
          }}
        >
          <TextField fieldClass="grow" icon="link" value={text()} onInput={setText} placeholder={t("tools.import.paste")} aria-label={t("tools.import.paste")} />
          <Button tone="primary" type="submit" disabled={!text().trim()}>
            {t("tools.import.look")}
          </Button>
        </form>
        <div class="row">
          <Button icon="file-archive" onClick={async () => openFile(await pickFile({ title: t("tools.import.pickFile"), extensions: ["mrpack", "zip", "pumice"] }))}>
            {t("tools.import.openFile")}
          </Button>
          <span class="hint">{t("tools.import.fileHint")}</span>
        </div>
      </section>

      <section class="section">
        <header>
          <h2 class="grow">{t("tools.import.onThisPc")}</h2>
          <Show when={launchers()}>
            <Button tone="ghost" size="s" icon="folder-open" onClick={elsewhere}>
              {t("tools.import.elsewhere")}
            </Button>
          </Show>
        </header>
        <Show when={launchers.error()}>
          {(e) => (
            <Show when={isMissing(e())} fallback={<ErrorNote error={e()} retry={launchers.refetch} />}>
              <Callout tone="warn" title={t("tools.missing")}>
                {t("tools.missingHint")}
              </Callout>
            </Show>
          )}
        </Show>
        <Show when={!launchers() && !launchers.error()}>
          <Skeleton h="150px" r="18px" />
        </Show>
        <Show when={launchers()}>
          {(l) => (
            <Show
              when={l().length}
              fallback={
                <div class="card">
                  <Empty icon="folder-input" title={t("tools.import.none")}>
                    {t("tools.import.noneHint")}
                  </Empty>
                </div>
              }
            >
              <div class="list">
                <For each={l()}>
                  {(x) => (
                    <button type="button" class="list-row ti-row" data-hover disabled={!x.instances} onClick={() => chooseFrom(x)}>
                      <span class="ti-letter" aria-hidden="true">
                        {x.name.slice(0, 1)}
                      </span>
                      <span class="ti-text">
                        <b>{x.name}</b>
                        <span class="muted truncate">{x.note ? tx(x.note) : x.path}</span>
                      </span>
                      <span class="muted">{x.instances ? t("tools.import.count", { count: x.instances }) : t("tools.import.noInstances")}</span>
                      <Show when={x.instances}>
                        <Icon name="chevron-right" />
                      </Show>
                    </button>
                  )}
                </For>
              </div>
            </Show>
          )}
        </Show>
      </section>

      <Show when={past()?.length}>
        <section class="section">
          <header>
            <h2>{t("tools.import.past")}</h2>
          </header>
          <div class="list">
            <For each={past()}>
              {(r) => (
                <div class="list-row ti-row">
                  <span class="ti-text">
                    <b>{t("tools.import.pastLine", { count: r.instances.length, name: nameOf(r.launcher) })}</b>
                    <span class="muted truncate">
                      {ago(r.at)} · {r.instances.map((i) => i.name).join(", ")}
                    </span>
                  </span>
                  <Show when={!r.undoneAt} fallback={<span class="muted">{t("tools.import.takenBack")}</span>}>
                    <Button size="s" icon="undo-2" onClick={() => undo(r)}>
                      {t("common.undo")}
                    </Button>
                  </Show>
                </div>
              )}
            </For>
          </div>
        </section>
      </Show>
    </>
  );
}
