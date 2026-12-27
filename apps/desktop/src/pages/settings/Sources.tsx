import { createSignal, For, Show } from "solid-js";
import { callRaw } from "../../api/client";
import { openExternal } from "../../lib/files";
import { t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { Badge, Button, Dialog, TextField, toast } from "../../ui/kit";
import { Group } from "./parts";

const TONE = { ready: "ok", needsKey: "warn", linkOut: undefined } as const;

/** Where content comes from, and the CurseForge key. */
export function SourcesGroup() {
  const list = useQuery("sources.list");
  const [asking, setAsking] = createSignal(false);
  const [key, setKey] = createSignal("");
  const save = async () => {
    await callRaw("sources.setCurseforgeKey", { key: key().trim() || null });
    setKey("");
    setAsking(false);
    await list.refetch();
    toast({ tone: "ok", title: t("settings.keySaved") });
  };
  return (
    <Group title={t("settings.sources")} hint={t("settings.sourcesHint")}>
      <For each={list()}>
        {(s) => (
          <div class="setting">
            <div class="text">
              <b>{s.name}</b>
              <span>{tx(s.reason) || s.kinds.map((k) => t(`shell.kind_${k}`)).join(", ")}</span>
            </div>
            <div class="control">
              <Badge tone={TONE[s.status]}>{t(`settings.source_${s.status}`)}</Badge>
              <Show when={s.id === "curseforge"}>
                <Button size="s" icon="key-round" onClick={() => void setAsking(true)}>
                  {t("settings.setKey")}
                </Button>
              </Show>
              <Button size="s" tone="ghost" icon="external-link" tip={t("settings.website")} onClick={() => openExternal(s.website)} />
            </div>
          </div>
        )}
      </For>
      <Dialog
        open={asking()}
        secure
        width={480}
        title={t("settings.curseforgeKey")}
        onClose={() => setAsking(false)}
        footer={
          <>
            <Button onClick={() => void setAsking(false)}>{t("common.cancel")}</Button>
            <Button tone="primary" onClick={save}>
              {t("common.save")}
            </Button>
          </>
        }
      >
        <div class="col">
          <p class="soft">{t("settings.curseforgeKeyBody")}</p>
          <TextField type="password" icon="key-round" value={key()} onInput={setKey} placeholder="$2a$10$…" autofocus />
          <Button size="s" tone="ghost" icon="external-link" style={{ "align-self": "flex-start" }} onClick={() => openExternal("https://console.curseforge.com/")}>
            console.curseforge.com
          </Button>
        </div>
      </Dialog>
    </Group>
  );
}
