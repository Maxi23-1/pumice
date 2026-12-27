// The tools, each shown by what it does with the player's own things.
import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import { useQuery, useRaw } from "../../../lib/query";
import { bytes, t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instances } from "../../../lib/state";
import { InstanceIcon } from "../../../ui/art";
import { Button, Icon, type IconName, TextField } from "../../../ui/kit";
import { type FoundLauncher, importPath, type SyncGroup } from "../api";
import { MergeArt } from "../merge/MergeArt";
import { StorageBar } from "../storage/StorageBar";
import { PaintArt } from "../textures/PaintArt";
import "../merge/merge.css";
import "../textures/textures.css";
import "./home.css";

const go = (path: string) => () => navigate(path);

export default function ToolsHome() {
  const launchers = useRaw<FoundLauncher[]>("importers.detect");
  const groups = useRaw<SyncGroup[]>("sync.groups", () => ({}), { on: (e) => e.type === "custom" && e.topic === "sync" });
  const areas = useQuery("app.storage");
  const [code, setCode] = createSignal("");
  const found = createMemo(() => (launchers() ?? []).filter((l) => l.instances));
  const total = () => (areas() ?? []).reduce((n, a) => n + a.bytes, 0);

  return (
    <>
      <header class="page-head">
        <div class="grow">
          <h1>{t("tools.home.title")}</h1>
          <p>{t("tools.home.hint")}</p>
        </div>
      </header>

      <div class="th">
        <div class="th-two">
          <section class="card th-big" data-hover data-part="tool-merge">
            <button type="button" class="tl-cover" aria-label={t("tools.merge.title")} onClick={go("/tools/merge")} />
            <MergeArt />
            <div class="th-text">
              <h2>{t("tools.merge.title")}</h2>
              <p>{t("tools.home.merge")}</p>
              <span class="th-go">
                {t("tools.home.mergeGo")} <Icon name="arrow-right" />
              </span>
            </div>
          </section>
          <section class="card th-big" data-hover data-part="tool-textures">
            <button type="button" class="tl-cover" aria-label={t("tools.tex.title")} onClick={go("/tools/textures")} />
            <PaintArt />
            <div class="th-text">
              <h2>{t("tools.tex.title")}</h2>
              <p>{t("tools.home.textures")}</p>
              <span class="th-go">
                {t("tools.home.texturesGo")} <Icon name="arrow-right" />
              </span>
            </div>
          </section>
        </div>

        <section class="card th-box" data-part="tool-import">
          <h2>{t("tools.import.title")}</h2>
          <p>{t("tools.home.import")}</p>
          <form
            class="row gap-s"
            onSubmit={(e) => {
              e.preventDefault();
              if (code().trim()) navigate(importPath(code()));
            }}
          >
            <TextField fieldClass="grow" icon="link" value={code()} onInput={setCode} placeholder={t("tools.import.paste")} aria-label={t("tools.import.paste")} />
            <Button type="submit" disabled={!code().trim()}>
              {t("tools.import.look")}
            </Button>
          </form>
          <div class="th-found">
            <For each={found().slice(0, 4)}>
              {(l) => (
                <button type="button" class="chip" onClick={go(`/tools/import?from=${encodeURIComponent(l.launcher)}&root=${encodeURIComponent(l.path)}`)}>
                  {l.name}
                  <span class="muted num">{l.instances}</span>
                </button>
              )}
            </For>
            <button type="button" class="chip" onClick={go("/tools/import")}>
              <Icon name="folder-input" />
              {t(found().length ? "tools.home.importMore" : "tools.home.importGo")}
            </button>
          </div>
        </section>

        <section class="card th-box th-sync" data-hover data-part="tool-sync">
          <button type="button" class="tl-cover" aria-label={t("tools.sync.title")} onClick={go("/tools/sync")} />
          <Linked />
          <h2>{t("tools.sync.title")}</h2>
          <p>{t("tools.home.sync")}</p>
          <span class="th-go">
            {groups()?.length ? t("tools.sync.groups", { count: groups()!.length }) : t("tools.home.syncGo")} <Icon name="arrow-right" />
          </span>
        </section>
      </div>

      <div class="list th-more">
        <More icon="server" title={t("tools.home.servers")} hint={t("tools.home.serversHint")} to="/servers/hosting" />
        <More icon="globe" title={t("tools.home.worlds")} hint={t("tools.home.worldsHint")} to="/worlds" />
        <More
          icon="hard-drive"
          title={t("tools.storage.title")}
          hint={
            <Show when={total()} fallback={t("tools.home.storageHint")}>
              {t("tools.home.storageUsed", { size: bytes(total()) })}
            </Show>
          }
          to="/tools/storage"
        >
          <Show when={total()}>
            <div class="th-bar">
              <StorageBar areas={areas()!} />
            </div>
          </Show>
        </More>
      </div>
    </>
  );
}

/** The player's own instances, joined by a line. */
const Linked = () => (
  <div class="th-linked" aria-hidden="true">
    <For each={instances().slice(0, 4)} fallback={<Icon name="folder-sync" size={40} />}>
      {(i) => <InstanceIcon instance={i} size={46} />}
    </For>
  </div>
);

const More = (props: { icon: IconName; title: string; hint: JSX.Element; to: string; children?: JSX.Element }) => (
  <button type="button" class="list-row th-row" data-hover onClick={go(props.to)}>
    <Icon name={props.icon} size={22} />
    <span class="th-row-text">
      <b>{props.title}</b>
      <span class="muted">{props.hint}</span>
    </span>
    {props.children}
    <Icon name="chevron-right" class="th-end" />
  </button>
);
