// The instances of one launcher: tick what to bring, then watch it arrive.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { call } from "../../../api/client";
import { ago, bytes, duration, sayError, t, tx } from "../../../lib/i18n";
import { useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { activeTasks, instanceById } from "../../../lib/state";
import { loaderName } from "../../../shell/loaders";
import { Badge, Button, Callout, Checkbox, Empty, ErrorNote, Icon, Progress, SearchField, Setting, Skeleton, Switch, toastError, tooltip } from "../../../ui/kit";
import { type Foreign, type FoundLauncher, type ImportResult, raw, task } from "../api";
import { ToolHead } from "../parts";

interface Defaults {
  minMb: number | null;
  maxMb: number | null;
  width: number | null;
  height: number | null;
  fullscreen: boolean | null;
  jvmArgs: string[];
}

export function Choose(props: { launcher: string; path?: string }) {
  const at = () => ({ launcher: props.launcher, path: props.path });
  // Names first; measuring big folders takes a while longer.
  const quick = useRaw<Foreign[]>("importers.scan", () => ({ ...at(), sizes: false }));
  const full = useRaw<Foreign[]>("importers.scan", () => quick() && { ...at(), sizes: true });
  const info = useRaw<FoundLauncher[]>("importers.detect", () => ({ path: props.path }));
  const defaults = useRaw<Defaults>("importers.settings", () => ({ ...at(), apply: false }));
  const list = () => full() ?? quick();
  const title = () => info()?.find((l) => l.launcher === props.launcher)?.name ?? t("tools.import.anotherLauncher");

  const [picked, setPicked] = createSignal<ReadonlySet<string>>(new Set());
  const [search, setSearch] = createSignal("");
  const [worlds, setWorlds] = createSignal(true);
  const [playtime, setPlaytime] = createSignal(true);
  const [settings, setSettings] = createSignal(true);
  const [useDefaults, setUseDefaults] = createSignal(false);
  const [result, setResult] = createSignal<ImportResult>();
  const [starting, setStarting] = createSignal(false);

  const possible = (f: Foreign) => !!f.mcVersion;
  const isHere = (f: Foreign) => !!f.imported && !!instanceById(f.imported);
  // Everything that is not here yet is ticked to begin with.
  createEffect(on(quick, (l) => l && setPicked(new Set(l.filter((f) => possible(f) && !isHere(f)).map((f) => f.id))), { defer: true }));

  const shown = createMemo(() => {
    const q = search().trim().toLowerCase();
    return (list() ?? []).filter((f) => !q || `${f.name} ${f.mcVersion} ${f.loader?.kind ?? ""} ${f.group ?? ""}`.toLowerCase().includes(q));
  });
  const chosen = () => (list() ?? []).filter((f) => picked().has(f.id));
  const size = () => chosen().reduce((n, f) => n + (f.size ?? 0), 0);
  const toggle = (id: string, v: boolean) => {
    const s = new Set(picked());
    if (v) s.add(id);
    else s.delete(id);
    setPicked(s);
  };
  const usable = () => shown().filter(possible);
  const allState = () => {
    const n = usable().filter((f) => picked().has(f.id)).length;
    return n === 0 ? false : n === usable().length ? true : ("mixed" as const);
  };
  const running = () => activeTasks().find((x) => x.kind === "importers.run");
  const hasDefaults = () => {
    const d = defaults();
    return !!d && (!!d.maxMb || !!d.width || !!d.fullscreen || !!d.jvmArgs.length);
  };

  const run = async () => {
    setStarting(true);
    try {
      const r = await task<ImportResult>("importers.run", {
        ...at(),
        instances: chosen().map((f) => f.id),
        mode: worlds() ? "copy" : "without_worlds",
        settings: settings(),
        playtime: playtime(),
      });
      if (useDefaults()) await raw("importers.settings", { ...at(), apply: true }).catch(toastError);
      setResult(r);
    } catch (e) {
      toastError(e);
    } finally {
      setStarting(false);
    }
  };

  return (
    <>
      <ToolHead back="/tools/import" title={t("tools.import.from", { name: title() })} hint={result() ? undefined : t("tools.import.copyHint")} />
      <Show when={result()}>{(r) => <Done result={r()} />}</Show>
      <Show when={!result() && (running() || starting())}>
        <section class="card ti-running" data-pad role="status">
          <h2>{running() ? tx(running()!.title) : t("tools.import.starting")}</h2>
          <Progress value={running()?.progress} label={t("tools.import.starting")} />
          <div class="row between">
            <span class="muted truncate">{tx(running()?.stage)}</span>
            <Button size="s" disabled={!running()} onClick={() => call("tasks.cancel", { id: running()!.id })}>
              {t("common.cancel")}
            </Button>
          </div>
          <p class="hint">{t("tools.import.keepGoing")}</p>
        </section>
      </Show>
      <Show when={!result() && !running() && !starting()}>
        <Show when={quick.error()}>{(e) => <ErrorNote error={e()} retry={quick.refetch} />}</Show>
        <Show when={!list() && !quick.error()}>
          <Skeleton h="320px" r="18px" />
        </Show>
        <Show when={list()?.length === 0}>
          <Empty icon="folder-input" title={t("tools.import.noInstances")} />
        </Show>
        <Show when={list()?.length}>
          <div class="row ti-tools">
            <Checkbox checked={allState()} label={t("common.all")} onChange={(v) => setPicked(new Set(v ? [...picked(), ...usable().map((f) => f.id)] : [...picked()].filter((id) => !usable().some((f) => f.id === id))))} />
            <span class="grow">{t("common.selected", { count: chosen().length })}</span>
            <Show when={list()!.length > 6}>
              <SearchField value={search()} onInput={setSearch} placeholder={t("common.search")} aria-label={t("common.search")} fieldStyle={{ width: "220px" }} />
            </Show>
          </div>
          <div class="list">
            <For each={shown()} fallback={<p class="muted ti-none">{t("common.noResults")}</p>}>
              {(f) => (
                <div class="list-row ti-row ti-inst" data-off={possible(f) ? undefined : ""} onClick={() => possible(f) && toggle(f.id, !picked().has(f.id))}>
                  <Show when={possible(f)} fallback={<Icon name="ban" />}>
                    <Checkbox checked={picked().has(f.id)} label={f.name} onChange={(v) => toggle(f.id, v)} />
                  </Show>
                  <Show when={f.icon} fallback={<span class="ti-letter">{f.name.slice(0, 1)}</span>}>
                    {(src) => <img class="tile-icon" src={src()} alt="" width="38" height="38" loading="lazy" />}
                  </Show>
                  <span class="ti-text">
                    <b class="truncate">{f.name}</b>
                    <span class="muted truncate">
                      {possible(f)
                        ? [
                            `${loaderName(f.loader?.kind)} ${f.mcVersion}`,
                            f.mods ? t("tools.import.mods", { count: f.mods }) : "",
                            f.worlds ? t("tools.import.worlds", { count: f.worlds }) : "",
                            f.playTimeSecs > 59 ? duration(f.playTimeSecs) : "",
                            f.lastPlayed ? ago(f.lastPlayed) : "",
                          ]
                            .filter(Boolean)
                            .join(" · ")
                        : t("tools.import.impossible")}
                    </span>
                  </span>
                  <Show when={f.warnings.length}>
                    <span class="ti-warn" tabindex="0" aria-label={f.warnings.map(tx).join(". ")} ref={(el) => tooltip(el, () => f.warnings.map(tx).join(". "))}>
                      <Icon name="triangle-alert" />
                    </span>
                  </Show>
                  <Show when={isHere(f)}>
                    <Badge tone="ok" icon="check">
                      {t("tools.import.here")}
                    </Badge>
                  </Show>
                  <span class="muted num ti-size">{f.size != null ? bytes(f.size) : ""}</span>
                </div>
              )}
            </For>
          </div>
          <section class="card ti-options">
            <Setting title={t("tools.import.optWorlds")} hint={t("tools.import.optWorldsHint")}>
              <Switch checked={worlds()} onChange={setWorlds} label={t("tools.import.optWorlds")} />
            </Setting>
            <Setting title={t("tools.import.optSettings")} hint={t("tools.import.optSettingsHint")}>
              <Switch checked={settings()} onChange={setSettings} label={t("tools.import.optSettings")} />
            </Setting>
            <Setting title={t("tools.import.optTime")} hint={t("tools.import.optTimeHint")}>
              <Switch checked={playtime()} onChange={setPlaytime} label={t("tools.import.optTime")} />
            </Setting>
            <Show when={hasDefaults()}>
              <Setting title={t("tools.import.optDefaults")} hint={t("tools.import.optDefaultsHint", { name: title(), what: describe(defaults()!) })}>
                <Switch checked={useDefaults()} onChange={setUseDefaults} label={t("tools.import.optDefaults")} />
              </Setting>
            </Show>
          </section>
          <div class="ti-bar">
            <span class="grow muted">{chosen().length && size() ? t("tools.import.space", { size: bytes(size()) }) : ""}</span>
            <Button tone="primary" size="l" icon="folder-input" disabled={!chosen().length} onClick={() => void run()}>
              {t("tools.import.bring", { count: chosen().length })}
            </Button>
          </div>
        </Show>
      </Show>
    </>
  );
}

const describe = (d: Defaults) =>
  [
    d.maxMb ? t("tools.import.defMemory", { size: bytes(d.maxMb * 1024 * 1024) }) : "",
    d.fullscreen ? t("tools.import.defFull") : d.width && d.height ? t("tools.import.defWindow", { w: String(d.width), h: String(d.height) }) : "",
    d.jvmArgs.length ? t("tools.import.defArgs") : "",
  ]
    .filter(Boolean)
    .join(", ");

function Done(props: { result: ImportResult }) {
  const good = () => props.result.instances.filter((i) => i.instance).length;
  const failed = () => props.result.instances.length - good();
  return (
    <>
      <Callout tone={failed() ? "warn" : "ok"} title={t("tools.import.brought", { count: good() })}>
        {failed() ? t("tools.import.failed", { count: failed() }) : t("tools.import.untouched")}
      </Callout>
      <div class="list ti-done">
        <For each={props.result.instances}>
          {(i) => (
            <div class="list-row ti-row">
              <Icon name={i.error ? "circle-x" : "circle-check"} class={i.error ? "ti-bad" : "ti-good"} />
              <span class="ti-text">
                <b class="truncate">{i.name}</b>
                <Show when={i.error || i.warnings.length}>
                  <span class="muted">{i.error ? [i.error.message, i.error.hint ?? ""].map(sayError).join(" ") : i.warnings.map(tx).join(". ")}</span>
                </Show>
              </span>
              <Show when={i.instance}>
                {(id) => (
                  <Button size="s" onClick={() => navigate(`/instance/${encodeURIComponent(id())}`)}>
                    {t("common.open")}
                  </Button>
                )}
              </Show>
            </div>
          )}
        </For>
      </div>
      <div class="ti-bar">
        <Button onClick={() => navigate("/tools/import")}>{t("tools.import.more")}</Button>
        <Button tone="primary" onClick={() => navigate("/")}>
          {t("common.done")}
        </Button>
      </div>
    </>
  );
}
