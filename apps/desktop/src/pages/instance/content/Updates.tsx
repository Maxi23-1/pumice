// Everything that could be newer, what changed in it, and what to take.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { ContentUpdate, InstallPlan } from "../../../api/types";
import { ago, bytes, t, tx } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { taskFor } from "../../../lib/state";
import { Badge, Button, Checkbox, Empty, ErrorNote, Icon, Skeleton } from "../../../ui/kit";
import { useInst } from "../data";
import * as ops from "../ops";
import { numbers, shortVersion } from "../parts";
import { PlanNotes } from "../compat/PlanNotes";
import { Changelog, soundsBreaking } from "./Changelog";
import { SubHead } from "./SubHead";

export default function Updates() {
  const d = useInst();
  const list = () => (d.updates()?.updates ?? []).filter((u) => d.updateFor(u.path));
  const mc = () => d.inst().mcVersion;
  const [off, setOff] = createSignal<ReadonlySet<string>>(new Set());
  const [open, setOpen] = createSignal<string>();
  const [logs, setLogs] = createSignal<ReadonlyMap<string, string>>(new Map());
  // Pinned files start unticked: taking one is a decision.
  const taken = (u: ContentUpdate) => (u.pinned ? off().has(u.path) : !off().has(u.path));
  const flip = (u: ContentUpdate) =>
    setOff((s) => {
      const next = new Set(s);
      next.has(u.path) ? next.delete(u.path) : next.add(u.path);
      return next;
    });
  const big = (u: ContentUpdate) => {
    const [a, b] = [numbers(shortVersion(u.current, mc())), numbers(shortVersion(u.version.number, mc()))];
    return a.length > 0 && b.length > 0 && a[0] !== b[0];
  };
  const breaking = (u: ContentUpdate) => soundsBreaking(logs().get(u.path) ?? "");
  // Read what the authors wrote, a few at a time, to warn before and not after.
  createEffect(
    on(
      () => list().map((u) => u.version.id).join(),
      async () => {
        const todo = list().slice(0, 60);
        const work = async () => {
          for (let u = todo.shift(); u; u = todo.shift()) {
            const it = u;
            const r = await call("content.changelog", { provider: it.version.provider, projectId: it.version.projectId, versionId: it.version.id }).catch(() => undefined);
            if (r) setLogs((m) => new Map(m).set(it.path, r.text));
          }
        };
        await Promise.all([work(), work(), work(), work()]);
      },
    ),
  );
  const groups = createMemo(() => {
    const care = (u: ContentUpdate) => !u.pinned && (big(u) || breaking(u) || u.version.channel !== "release");
    const all = list();
    return [
      { id: "care", items: all.filter(care) },
      { id: "plain", items: all.filter((u) => !u.pinned && !care(u)) },
      { id: "pinned", items: all.filter((u) => u.pinned) },
    ].filter((g) => g.items.length);
  });
  const chosen = createMemo(() => list().filter(taken));

  // What the chosen updates bring along, and whether they fit together.
  const [plan, setPlan] = createSignal<InstallPlan>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(
    on(chosen, (l) => {
      clearTimeout(timer);
      if (!l.length) return void setPlan();
      timer = setTimeout(async () => {
        const r = await call("content.install", {
          instance: d.id,
          items: l.map((u) => ({ provider: u.version.provider, projectId: u.version.projectId, versionId: u.version.id })),
          dryRun: true,
        }).catch(() => undefined);
        if (chosen() === l) setPlan(r?.plan ?? undefined);
      }, 250);
    }),
  );
  const extra = () => plan()?.steps.filter((s) => s.reason === "dependency" && !s.replaces) ?? [];
  const busy = () => !!taskFor(d.id, "content.");

  return (
    <>
      <SubHead title={t("instance.updates")} back={() => navigate(d.at("content"))} hint={t("instance.updatesHint")}>
        <Button icon="refresh-cw" tone="ghost" tip={t("common.refresh")} onClick={d.updates.refetch} />
        <Show when={list().length}>
          <Button tone="primary" icon="download" disabled={!chosen().length} busy={busy()} onClick={() => ops.update(d, chosen().map((u) => u.path))}>
            {t("instance.takeUpdates", { count: chosen().length })}
          </Button>
        </Show>
      </SubHead>
      <Show when={d.updates.error()}>
        <ErrorNote error={d.updates.error()} retry={d.updates.refetch} />
      </Show>
      <Show when={d.updates() || d.updates.error() || !d.updates.loading()} fallback={<Skeleton h="240px" r="18px" />}>
        <Show
          when={list().length}
          fallback={
            <Show when={!d.updates.error()}>
              <Empty icon="check-check" title={t("instance.allNew")}>
                {t("instance.allNewBody", { count: d.updates()?.checked ?? 0 })}
              </Empty>
            </Show>
          }
        >
          <Show when={extra().length || plan()?.problems.length}>
            <div class="callout" data-tone={plan()!.problems.some((p) => p.serious) ? "warn" : "info"} style={{ "margin-bottom": "18px" }}>
              <Icon name={plan()!.problems.some((p) => p.serious) ? "triangle-alert" : "info"} />
              <div>
                <Show when={extra().length}>
                  <div>{t("instance.alsoInstalls", { list: extra().map((s) => s.title).join(", ") })}</div>
                </Show>
                <For each={plan()!.problems}>{(p) => <div>{tx(p.message)}</div>}</For>
              </div>
            </div>
          </Show>
          <PlanNotes plan={plan()} />
          <For each={groups()}>
            {(g) => (
              <section class="ins-section">
                <header>
                  <h2>{t(`instance.up_${g.id}`)}</h2>
                  <span class="muted">{t(`instance.up_${g.id}Hint`)}</span>
                </header>
                <div class="list">
                  <For each={g.items}>
                    {(u) => (
                      <div class="ins-update" data-open={open() === u.path ? "" : undefined}>
                        <div class="ins-update-row" onClick={(e) => !(e.target as Element).closest("button") && setOpen(open() === u.path ? undefined : u.path)}>
                          <Checkbox checked={taken(u)} label={u.name} onChange={() => flip(u)} />
                          <span class="tile-icon ins-entry-icon" style={{ width: "36px", height: "36px" }}>
                            <Show when={u.iconUrl} fallback={<Icon name="package" />}>
                              <img src={assetUrl(u.iconUrl!)} width={36} height={36} alt="" loading="lazy" />
                            </Show>
                          </span>
                          <div class="grow">
                            <div class="row gap-s">
                              <b class="truncate">{u.name}</b>
                              <Show when={u.version.channel !== "release"}>
                                <Badge tone="warn">{t(`instance.channel_${u.version.channel}`)}</Badge>
                              </Show>
                              <Show when={big(u)}>
                                <Badge tone="info" tip={t("instance.bigTip")}>{t("instance.bigStep")}</Badge>
                              </Show>
                              <Show when={breaking(u)}>
                                <Badge tone="warn" icon="triangle-alert" tip={t("instance.breakingTip")}>
                                  {t("instance.readFirst")}
                                </Badge>
                              </Show>
                            </div>
                            <span class="ins-jump num">
                              <span class="muted">{shortVersion(u.current, mc())}</span>
                              <Icon name="arrow-right" size={13} />
                              <b>{shortVersion(u.version.number, mc())}</b>
                              <span class="muted">
                                · {ago(u.version.publishedAt)} · {bytes(u.version.files.find((f) => f.primary)?.size ?? u.version.files[0]?.size ?? 0)}
                              </span>
                            </span>
                          </div>
                          <Button size="s" tone="ghost" iconEnd={open() === u.path ? "chevron-up" : "chevron-down"} aria-expanded={open() === u.path} onClick={() => void setOpen(open() === u.path ? undefined : u.path)}>
                            {t("instance.changes")}
                          </Button>
                        </div>
                        <Show when={open() === u.path}>
                          <Changelog version={u.version} />
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </section>
            )}
          </For>
          <p class="muted" style={{ "margin-top": "16px" }}>
            {t("instance.updatesUndo")}
          </p>
        </Show>
      </Show>
    </>
  );
}
