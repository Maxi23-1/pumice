// Which mods of an instance go to a server, before it is made, and what was taken out after.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { PlannedMod, ServerView, Software } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { Button, ErrorNote, Icon, Skeleton, Switch } from "../../../ui/kit";
import { isActive, run, startServer } from "./shared";

export function ModsPreview(props: { instance: string; software: Software; wishes: Record<string, boolean>; onChange: (w: Record<string, boolean>) => void }) {
  const [plan, setPlan] = createSignal<PlannedMod[]>();
  const [error, setError] = createSignal<unknown>();
  const [open, setOpen] = createSignal(false);
  const [all, setAll] = createSignal(false);
  const key = createMemo(() => `${props.instance}\n${props.software}`);
  const load = async () => {
    const asked = key();
    setPlan();
    setError();
    try {
      const p = await run("hosting.previewMods", { instance: props.instance, software: props.software });
      if (asked === key()) setPlan(p);
    } catch (e) {
      if (asked === key()) setError(e);
    }
  };
  createEffect(on(key, () => void load()));
  const goes = (m: PlannedMod) => props.wishes[m.path] ?? m.goes;
  const out = () => (plan() ?? []).filter((m) => !goes(m)).length;
  const order = { client: 0, unsure: 1, server: 2 };
  const rows = createMemo(() => [...(plan() ?? [])].filter((m) => all() || !m.goes).sort((a, b) => order[a.verdict] - order[b.verdict] || a.name.localeCompare(b.name)));
  const set = (m: PlannedMod, on: boolean) => {
    const { [m.path]: _, ...rest } = props.wishes;
    props.onChange(on === m.goes ? rest : { ...rest, [m.path]: on });
  };
  return (
    <Show when={!error()} fallback={<ErrorNote error={error()} retry={load} />}>
      <Show when={plan()} fallback={<div class="hst-mods" aria-busy="true"><p class="muted">{t("hosting.modsLooking")}</p><Skeleton h="24px" /></div>}>
        <Show when={plan()!.length}>
          <section class="hst-mods" data-part="hosting-mods">
            <div class="row">
              <Icon name="package-check" size={22} />
              <span class="grow">
                <b>{t("hosting.modsOut", { count: out() })}</b>
                <span class="muted">{t("hosting.modsGo", { count: plan()!.length - out() })}</span>
              </span>
              <Button size="s" tone="ghost" iconEnd={open() ? "chevron-up" : "chevron-down"} aria-expanded={open()} onClick={() => void setOpen(!open())}>
                {t(open() ? "common.hide" : "hosting.modsLook")}
              </Button>
            </div>
            <Show when={open()}>
              <div class="hst-mods-list">
                <For each={rows()}>
                  {(m) => (
                    <div data-off={goes(m) ? undefined : ""}>
                      <Show when={m.iconUrl} fallback={<Icon name="puzzle" size={28} />}>
                        <img src={assetUrl(m.iconUrl)} width="28" height="28" alt="" loading="lazy" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
                      </Show>
                      <span class="grow">
                        <b class="truncate">{m.name}</b>
                        <span class="muted">{tx(m.reason)}</span>
                      </span>
                      <Switch label={t("hosting.modsTake", { name: m.name })} checked={goes(m)} onChange={(v) => set(m, v)} />
                    </div>
                  )}
                </For>
              </div>
              <Show when={!all() && rows().length < plan()!.length}>
                <Button size="s" tone="ghost" icon="chevron-down" style={{ "align-self": "flex-start" }} onClick={() => void setAll(true)}>
                  {t("hosting.modsAll", { count: plan()!.length })}
                </Button>
              </Show>
            </Show>
          </section>
        </Show>
      </Show>
    </Show>
  );
}

const [seen, setSeen] = createSignal<ReadonlySet<string>>(new Set());

/** What Pumice switched off by itself because the server did not start with it. */
export function TakenOut(props: { server: ServerView }) {
  const s = () => props.server;
  const list = () => Object.entries(s().takenOut ?? {}).filter(([, x]) => x.by_start);
  const key = () => `${s().id}:${list().map(([p]) => p).join()}`;
  const name = (path: string) => s().content?.find((e) => e.path === path)?.name ?? path.split("/").pop()!;
  const back = async (path: string) => {
    await call("hosting.content.toggle", { server: s().id, paths: [path], enabled: true });
  };
  return (
    <Show when={list().length && !seen().has(key())}>
      <section class="card hst-came" data-part="hosting-taken-out">
        <Icon name="wrench" size={26} />
        <div class="grow">
          <h2>{t("hosting.takenTitle", { count: list().length })}</h2>
          <p class="soft">{t(s().proving && !isActive(s()) ? "hosting.takenStill" : "hosting.takenBody")}</p>
          <div class="hst-mods-list">
            <For each={list()}>
              {([path, x]) => (
                <div>
                  <span class="grow">
                    <b class="truncate">{name(path)}</b>
                    <span class="muted">{tx(x.reason)}</span>
                  </span>
                  <Button size="s" icon="rotate-ccw" disabled={isActive(s())} tip={isActive(s()) ? t("hosting.stopFirst") : undefined} onClick={() => back(path)}>
                    {t("hosting.takenBack")}
                  </Button>
                </div>
              )}
            </For>
          </div>
          <Show when={s().proving && !isActive(s())}>
            <Button size="s" tone="primary" icon="power" onClick={() => startServer(s())}>
              {t("hosting.startAgain")}
            </Button>
          </Show>
        </div>
        <Button size="s" tone="ghost" icon="x" tip={t("common.close")} onClick={() => setSeen((x) => new Set(x).add(key()))} />
      </section>
    </Show>
  );
}
