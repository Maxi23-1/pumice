import { createSignal, For, Show } from "solid-js";
import { callRaw } from "../../api/client";
import { openExternal } from "../../lib/files";
import { t, tx } from "../../lib/i18n";
import { useRaw } from "../../lib/query";
import { Badge, Button, Dialog, TextField, toast } from "../../ui/kit";
import { Group } from "./parts";

interface Source {
  id: string;
  name: string;
  website: string;
  integrated: boolean;
  status?: string;
  note?: { key: string; en: string } | string | null;
}

/** Where content comes from, and the CurseForge key. */
export function SourcesGroup() {
  const list = useRaw<Source[] | { sources: Source[] }>("sources.list");
  const [asking, setAsking] = createSignal(false);
  const [key, setKey] = createSignal("");
  const sources = () => {
    const v = list();
    return Array.isArray(v) ? v : (v?.sources ?? []);
  };
  const save = async () => {
    await callRaw("sources.setCurseforgeKey", { key: key().trim() || null });
    setKey("");
    setAsking(false);
    await list.refetch();
    toast({ tone: "ok", title: t("settings.keySaved") });
  };
  return (
    <Group title={t("settings.sources")} hint={t("settings.sourcesHint")}>
      <For each={sources()}>
        {(s) => (
          <div class="setting">
            <div class="text">
              <b>{s.name}</b>
              <span>{tx(s.note)}</span>
            </div>
            <div class="control">
              <Show when={s.integrated} fallback={<Badge>{t("settings.linkOnly")}</Badge>}>
                <Badge tone={s.status === "needsKey" ? "warn" : "ok"}>{s.status === "needsKey" ? t("settings.needsKey") : t("settings.connected")}</Badge>
              </Show>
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
