// Files whose authors only allow downloads from their own page: people open the page, Pumice notices
// the file in the Downloads folder and does the rest.
import { createSignal, For, onMount, Show } from "solid-js";
import { callRaw } from "../../api/client";
import type { ManualFile, TaskInfo } from "../../api/types";
import { copyText, openExternal } from "../../lib/files";
import { bytes, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { taskFor, waitTask } from "../../lib/state";
import { Button, Dialog, Spinner, toast, toastError } from "../../ui/kit";
import "./stores.css";

/** The missing files of an instance that came from a pack. Waits for them while it is shown. */
export function ByHand(props: { instance: string; files: ManualFile[]; done: () => void }) {
  const status = useQuery("packs.status", () => ({ instance: props.instance }), { on: (e) => e.type === "contentChanged" && e.instance === props.instance });
  const left = () => status()?.needsManual ?? props.files;
  onMount(async () => {
    try {
      const running = taskFor(props.instance, "packs.awaitManual");
      const task = running ?? ((await callRaw("packs.awaitManual", { instance: props.instance })) as TaskInfo);
      const r = (await waitTask(task)).result as { remaining: ManualFile[] };
      if (r.remaining.length) return;
      toast({ tone: "ok", title: t("stores.handDone") });
      props.done();
    } catch (e) {
      if ((e as { code?: string }).code !== "cancelled") toastError(e);
    }
  });
  return (
    <>
      <div class="list">
        <For each={left()}>
          {(f) => (
            <div class="list-row">
              <span class="grow">
                <b class="truncate" style={{ display: "block" }}>
                  {f.name}
                </b>
                <Show when={f.size}>
                  <span class="muted">{bytes(f.size!)}</span>
                </Show>
              </span>
              <Show
                when={f.pageUrl}
                fallback={
                  <Button size="s" icon="copy" onClick={() => copyText(f.name)}>
                    {t("stores.copyName")}
                  </Button>
                }
              >
                {(u) => (
                  <Button size="s" iconEnd="external-link" onClick={() => openExternal(u())}>
                    {t("stores.openPage")}
                  </Button>
                )}
              </Show>
            </div>
          )}
        </For>
      </div>
      <p class="store-hand" role="status">
        <Spinner size={16} />
        {t("stores.waiting")}
      </p>
    </>
  );
}

const [asked, setAsked] = createSignal<{ instance: string; files: ManualFile[] }>();
export const askByHand = (instance: string, files: ManualFile[]) => setAsked({ instance, files });

export const ByHandHost = () => (
  <Show when={asked()} keyed>
    {(a) => (
      <Dialog open width={580} title={t("stores.handTitle", { count: a.files.length })} onClose={() => setAsked()} footer={<Button onClick={() => setAsked()}>{t("stores.later")}</Button>}>
        <p class="soft store-intro">{t("stores.handBody")}</p>
        <ByHand {...a} done={() => setAsked()} />
      </Dialog>
    )}
  </Show>
);
