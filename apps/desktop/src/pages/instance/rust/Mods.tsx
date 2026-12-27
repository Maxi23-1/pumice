// Mods, packs and shaders of a Rust Edition instance: what is there, and the catalogue to add more.
import { For, lazy, Match, Show, Suspense, Switch as Choose } from "solid-js";
import type { HorizonMod } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { t, tx } from "../../../lib/i18n";
import { navigate, segments } from "../../../lib/router";
import { gameOf, taskFor } from "../../../lib/state";
import { openFolder } from "../../../shell/actions";
import { RemoteIcon } from "../../../ui/art";
import { Badge, Button, Callout, Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, Skeleton, Switch, toastError } from "../../../ui/kit";
import { useInst } from "../data";
import { Section } from "../parts";
import { kindIcon, KINDS, rebuild, remove, report, toggle, updatable, update } from "./model";
import "./rust.css";

const Catalogue = lazy(() => import("./Catalogue"));
const About = lazy(() => import("./About"));

export default function Mods() {
  return (
    <Suspense fallback={<Skeleton h="320px" r="18px" />}>
      <Choose fallback={<Installed />}>
        <Match when={segments()[3] === "browse"}>
          <Catalogue />
        </Match>
        <Match when={segments()[3] === "about" && segments()[4]} keyed>
          {(id) => <About id={id} />}
        </Match>
      </Choose>
    </Suspense>
  );
}

function Installed() {
  const d = useInst();
  const list = d.rust;
  const items = () => list()?.items ?? [];
  const busy = () => !!taskFor(d.id);
  const locked = () => busy() || !!gameOf(d.id);
  const browse = () => navigate(d.at("mods/browse"));
  return (
    <div class="rust">
      <Show when={list.error() && !list()}>
        <ErrorNote error={list.error()} retry={list.refetch} />
      </Show>
      <Show when={list()} fallback={<Show when={!list.error()}><Skeleton h="260px" r="18px" /></Show>}>
        <Show
          when={items().length}
          fallback={
            <Empty
              icon="blocks"
              title={t("rust.emptyTitle")}
              actions={
                <Button tone="primary" size="l" icon="compass" onClick={browse}>
                  {t("rust.browse")}
                </Button>
              }
            >
              {t("rust.emptyBody")}
            </Empty>
          }
        >
          <div class="rust-top">
            <p class="muted grow">{t("rust.listHint")}</p>
            <Show when={updatable(list()).length}>
              <Button tone="soft" icon="download" disabled={locked()} onClick={() => update(d)}>
                {t("rust.updateAll", { count: updatable(list()).length })}
              </Button>
            </Show>
            <Button tone="primary" icon="plus" onClick={browse}>
              {t("rust.addMore")}
            </Button>
          </div>
          <Show when={list()!.needsBuild && !busy()}>
            <Callout
              tone="info"
              icon="hammer"
              title={t("rust.waitingTitle")}
              actions={
                <Button size="s" tone="soft" disabled={locked()} onClick={() => rebuild(d)}>
                  {t("rust.buildNow")}
                </Button>
              }
            >
              {t("rust.waitingBody")}
            </Callout>
          </Show>
          <For each={KINDS.filter((k) => items().some((m) => m.kind === k.id))}>
            {(k) => (
              <Section title={t(`rust.kind_${k.id}`)}>
                <div class="list rust-list">
                  <For each={items().filter((m) => m.kind === k.id)}>{(m) => <Row m={m} locked={locked()} />}</For>
                </div>
              </Section>
            )}
          </For>
        </Show>
      </Show>
    </div>
  );
}

function Row(props: { m: HorizonMod; locked: boolean }) {
  const d = useInst();
  const m = () => props.m;
  const build = () => d.rustState()?.build?.number ?? "";
  const about = () => m().listed && navigate(d.at(`mods/about/${encodeURIComponent(m().id)}`));
  const menu = (): MenuEntry[] => [
    m().listed && { label: t("rust.about"), icon: "info", onSelect: about },
    !!m().update && { label: t("rust.updateTo", { version: m().update! }), icon: "download", disabled: props.locked, onSelect: () => update(d, [m().id]).catch(toastError) },
    !!m().source && { label: t("rust.page"), icon: "external-link", onSelect: () => openExternal(m().source!) },
    { label: t("common.openFolder"), icon: "folder-open", onSelect: () => openFolder(d.id, m().file.split("/")[0]) },
    { separator: true },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", disabled: props.locked, onSelect: () => remove(d, m()).catch(toastError) },
  ];
  return (
    <div class="rust-row" data-off={m().enabled ? undefined : ""} onContextMenu={(e) => openMenu(e, menu())}>
      <Show when={m().icon} fallback={<span class="tile-icon rust-noicon"><Icon name={kindIcon(m().kind)} size={22} /></span>}>
        <RemoteIcon url={m().icon} name={m().name} size={44} />
      </Show>
      <button type="button" class="rust-row-text" disabled={!m().listed} onClick={about}>
        <span class="row gap-s">
          <b class="truncate">{m().name}</b>
          <span class="muted num rust-version">{m().version}</span>
          <Show when={m().dependency}>
            <span class="muted rust-small">{t("rust.needed")}</span>
          </Show>
        </span>
        <span class="muted truncate rust-summary">{m().summary}</span>
      </button>
      <Choose>
        <Match when={m().state === "failed"}>
          <Badge tone="danger" icon="circle-alert">{t("rust.state_failed")}</Badge>
        </Match>
        <Match when={m().state === "waiting"}>
          <Badge tone="info" icon="hammer">{t("rust.state_waiting")}</Badge>
        </Match>
        <Match when={m().update}>
          <Badge tone="accent" icon="download">{t("rust.state_update")}</Badge>
        </Match>
      </Choose>
      <Switch checked={m().enabled} disabled={props.locked} label={t("rust.switch", { name: m().name })} onChange={(v) => toggle(d, m(), v)} />
      <MenuButton size="s" tone="ghost" icon="ellipsis" tip={t("common.more")} items={menu} />
      <Show when={m().problem}>
        {(p) => (
          <div class="rust-problem">
            <span class="grow">
              {tx(p())} {t("rust.playsWithout")}
            </span>
            <Show when={m().state === "failed"}>
              <Button size="s" icon="rotate-cw" disabled={props.locked} onClick={() => rebuild(d)}>
                {t("common.retry")}
              </Button>
            </Show>
            <Show when={m().source}>
              <Button size="s" tone="ghost" icon="message-square" onClick={() => report(m(), build())}>
                {t("rust.tellAuthor")}
              </Button>
            </Show>
            <Show when={m().details}>
              <details>
                <summary>{t("rust.details")}</summary>
                <pre class="mono selectable">{m().details}</pre>
              </details>
            </Show>
          </div>
        )}
      </Show>
    </div>
  );
}
