// Files dropped anywhere: modpacks open the import page, everything else goes into an instance.
import { createSignal, For, Show } from "solid-js";
import { useFileDrop } from "../lib/files";
import { t } from "../lib/i18n";
import { navigate, segments } from "../lib/router";
import { instanceById, instances, runTask } from "../lib/state";
import { InstanceIcon } from "../ui/art";
import { Button, Dialog, Icon, toast, toastError } from "../ui/kit";
import { loaderName } from "./loaders";

const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function DropHost() {
  const [files, setFiles] = createSignal<string[]>();
  const over = useFileDrop((paths) => {
    const pack = paths.find((p) => /\.(mrpack|pumice)$/i.test(p));
    if (pack) return navigate(`/tools/import?path=${encodeURIComponent(pack)}`);
    const here = segments()[0] === "instance" ? segments()[1] : undefined;
    if (here && instanceById(here)) return void add(here, paths);
    setFiles(paths);
  });

  const add = async (instance: string, paths: string[]) => {
    setFiles();
    try {
      const done = await runTask("content.installFiles", { instance, paths });
      const failed = done.filter((f) => f.error);
      let good = done.filter((f) => f.outcome === "installed").length;
      // Worlds and packs have their own way in.
      for (const f of done.filter((f) => f.outcome === "handoff")) {
        if (f.kind === "modpack") return navigate(`/tools/import?path=${encodeURIComponent(f.path)}`);
        good += (await runTask("worlds.import", { instance, source: f.path })).length;
      }
      if (good) toast({ tone: "ok", title: t("shell.filesAdded", { count: good, name: instanceById(instance)?.name ?? "" }) });
      for (const f of failed) toastError(f.error);
    } catch (e) {
      toastError(e);
    }
  };

  return (
    <>
      <Show when={over()}>
        <div class="drop-veil" aria-hidden="true">
          <Icon name="download" size={44} />
          <b>{t("shell.dropHere")}</b>
          <span>{t("shell.dropHint")}</span>
        </div>
      </Show>
      <Dialog open={!!files()} width={460} title={t("shell.dropWhere", { count: files()?.length ?? 0 })} onClose={() => setFiles()}>
        <div class="col">
          <p class="soft truncate">{files()?.map(nameOf).join(", ")}</p>
          <div class="list" style={{ "max-height": "46vh", overflow: "auto" }}>
            <For each={instances()}>
              {(i) => (
                <button type="button" class="list-row" style={{ width: "100%", "text-align": "start" }} onClick={() => add(i.id, files()!)}>
                  <InstanceIcon instance={i} size={36} />
                  <span class="grow">
                    <b class="truncate" style={{ display: "block" }}>
                      {i.name}
                    </b>
                    <span class="muted" style={{ "font-size": "var(--p-text-s)" }}>
                      {loaderName(i.loader?.kind)} {i.mcVersion}
                    </span>
                  </span>
                  <Icon name="plus" />
                </button>
              )}
            </For>
          </div>
          <Show when={files()?.some((f) => /\.zip$/i.test(f))}>
            <Button icon="package-open" onClick={() => (navigate(`/tools/import?path=${encodeURIComponent(files()![0]!)}`), setFiles())}>
              {t("shell.dropPack")}
            </Button>
          </Show>
        </div>
      </Dialog>
    </>
  );
}
