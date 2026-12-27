// Where things come from: which stores and server lists are asked, and nothing that needs an account.
import { createSignal, For, Show } from "solid-js";
import { callRaw } from "../../api/client";
import { openExternal } from "../../lib/files";
import { hasKey, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { appSettings, setSettings } from "../../lib/state";
import { Badge, Button, Dialog, Icon, Select, Setting, Switch, TextField, toast } from "../../ui/kit";
import { StoreMark } from "../discover/store-mark";
import { contentSettings, setContentSettings } from "../discover/stores";
import { Group } from "./parts";

const CONSOLE = "https://console.curseforge.com/";

export function SourcesGroup() {
  const list = useQuery("sources.list", () => ({}), { on: ["settingsChanged"] });
  const servers = useQuery("serverlist.sources", () => ({}), { on: ["settingsChanged"] });
  const stores = () => (list() ?? []).filter((s) => s.status !== "linkOut");
  const links = () => (list() ?? []).filter((s) => s.status === "linkOut");
  const on = () => stores().filter((s) => s.enabled);
  const curseforge = () => list()?.find((s) => s.id === "curseforge");
  const [open, setOpen] = createSignal(false);

  const toggleStore = (id: string, yes: boolean) => {
    const { disabledSources, store } = contentSettings();
    const off = disabledSources.filter((x) => x !== id);
    return setContentSettings({ disabledSources: yes ? off : [...off, id], ...(!yes && store === id ? { store: "" } : {}) });
  };
  const toggleServers = (id: string, yes: boolean) => {
    const saved = (appSettings()?.modules as Record<string, { disabledServerSources?: string[] }> | undefined)?.worlds?.disabledServerSources ?? [];
    const off = saved.filter((x) => x !== id);
    return setSettings({ modules: { worlds: { disabledServerSources: yes ? off : [...off, id] } } });
  };
  const about = (s: { id: string; kinds: string[] }) => (hasKey(`stores.about_${s.id}`) ? t(`stores.about_${s.id}`) : s.kinds.map((k) => t(`shell.kind_${k}`)).join(", "));

  return (
    <>
      <Group title={t("settings.sources")} hint={t("stores.settingsHint")}>
        <For each={stores()}>
          {(s) => (
            <div class="setting">
              <StoreMark store={s.id} size={26} />
              <div class="text">
                <b>{s.name}</b>
                <span>{s.status === "ready" ? about(s) : tx(s.reason)}</span>
              </div>
              <div class="control">
                <Button size="s" tone="ghost" icon="external-link" tip={t("settings.website")} onClick={() => openExternal(s.website)} />
                <Switch checked={s.enabled !== false} label={s.name} disabled={s.enabled !== false && on().length < 2} onChange={(v) => toggleStore(s.id, v)} />
              </div>
            </div>
          )}
        </For>
        <Setting title={t("stores.prefer")} hint={t("stores.preferHint")}>
          <Select value={contentSettings().store} label={t("stores.prefer")} onChange={(v) => void setContentSettings({ store: v })} options={[{ value: "", label: t("stores.ask") }, ...on().map((s) => ({ value: s.id, label: s.name }))]} />
        </Setting>
      </Group>
      <Group title={t("stores.servers")} hint={t("stores.serversHint")}>
        <For each={servers()}>
          {(s) => (
            <div class="setting">
              <div class="text">
                <b>{s.name}</b>
                <span>{s.website.replace(/^https:\/\/(www\.)?/, "").replace(/\/$/, "")}</span>
              </div>
              <div class="control">
                <Button size="s" tone="ghost" icon="external-link" tip={t("settings.website")} onClick={() => openExternal(s.website)} />
                <Switch checked={s.enabled} label={s.name} onChange={(v) => toggleServers(s.id, v)} />
              </div>
            </div>
          )}
        </For>
      </Group>
      <Show when={links().length}>
        <Group title={t("stores.links")} hint={t("stores.linksHint")} bare>
          <div class="row wrap gap-s">
            <For each={links()}>
              {(s) => (
                <Button size="s" iconEnd="external-link" onClick={() => openExternal(s.website)}>
                  {s.name}
                </Button>
              )}
            </For>
          </div>
        </Group>
      </Show>
      <Show when={curseforge()}>
        {(s) => (
          <section class="set-group">
            <button type="button" class="src-more" aria-expanded={open()} onClick={() => setOpen(!open())}>
              <Icon name="chevron-right" size={18} />
              {t("stores.advanced")}
            </button>
            <Show when={open()}>
              <div class="card">
                <OwnKey active={!!s().ownKey} changed={list.refetch} />
              </div>
            </Show>
          </section>
        )}
      </Show>
    </>
  );
}

function OwnKey(props: { active: boolean; changed: () => unknown }) {
  const [asking, setAsking] = createSignal(false);
  const [key, setKey] = createSignal("");
  const store = async (value: string | null) => {
    await callRaw("sources.setCurseforgeKey", { key: value });
    setKey("");
    setAsking(false);
    await props.changed();
    toast({ tone: "ok", title: t(value ? "settings.keySaved" : "stores.keyRemoved") });
  };
  return (
    <Setting title={t("stores.ownKey")} hint={t("stores.ownKeyHint")}>
      <Show when={props.active}>
        <Badge tone="ok">{t("stores.ownKeyOn")}</Badge>
        <Button size="s" onClick={() => store(null)}>
          {t("stores.removeKey")}
        </Button>
      </Show>
      <Button size="s" icon="key-round" onClick={() => void setAsking(true)}>
        {t("settings.setKey")}
      </Button>
      <Dialog
        open={asking()}
        secure
        width={480}
        title={t("stores.ownKey")}
        onClose={() => setAsking(false)}
        footer={
          <>
            <Button onClick={() => void setAsking(false)}>{t("common.cancel")}</Button>
            <Button tone="primary" disabled={!key().trim()} onClick={() => store(key().trim())}>
              {t("common.save")}
            </Button>
          </>
        }
      >
        <div class="col">
          <p class="soft">{t("stores.ownKeyBody")}</p>
          <TextField type="password" icon="key-round" value={key()} onInput={setKey} placeholder="$2a$10$…" autofocus />
          <Button size="s" tone="ghost" icon="external-link" style={{ "align-self": "flex-start" }} onClick={() => openExternal(CONSOLE)}>
            console.curseforge.com
          </Button>
        </div>
      </Dialog>
    </Setting>
  );
}
