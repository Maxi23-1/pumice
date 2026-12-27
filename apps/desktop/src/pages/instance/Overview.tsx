import { createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { assetUrl, call } from "../../api/client";
import { ago, bytes, date, duration, num, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { play, openFolder } from "../../shell/actions";
import { shotMenu, worldMenuOf } from "../../shell/menus";
import { Button, Icon, type IconName, MenuButton, openMenu, Skeleton } from "../../ui/kit";
import { Rich } from "../discover/Rich";
import { useInst } from "./data";
import * as ops from "./ops";
import { Section } from "./parts";
import "./compat/compat.css";
import { discover, type Problem } from "./problems";
import { Attention as RustAttention } from "./rust/Notes";
import { isRust } from "./rust/tabs";
import { Shared } from "./Shared";

export function ProblemRow(props: { p: Problem }) {
  return (
    <div class="ins-problem" data-tone={props.p.tone}>
      <Icon name={props.p.icon} />
      <span class="grow">{props.p.text}</span>
      <Show when={props.p.fix}>
        {(f) => (
          <Button size="s" tone="soft" onClick={() => f().run() as Promise<void>}>
            {f().label}
          </Button>
        )}
      </Show>
      <Show when={props.p.more?.some(Boolean)}>
        <MenuButton size="s" tone="ghost" icon="ellipsis" tip={t("instance.otherWays")} items={() => props.p.more!} />
      </Show>
    </div>
  );
}

export default function Overview() {
  const d = useInst();
  return (
    <div class="ins-over">
      <div class="ins-over-main">
        <Show when={isRust(d)} fallback={<Attention />}>
          <RustAttention />
        </Show>
        <Jump />
        <Show when={!isRust(d)}>
          <Section title={t("instance.sharedTitle")}>
            <Shared />
          </Section>
        </Show>
        <Shots />
        <Notes />
      </div>
      <aside class="ins-over-side">
        <Facts />
        <Section title={t("instance.folders")}>
          <div class="ins-folders">
            <For
              each={
                [
                  ["", "folder-open", "folderGame"],
                  [isRust(d) ? "horizon-mods" : "mods", "blocks", "folderMods"],
                  ["resourcepacks", "palette", "folderPacks"],
                  ["screenshots", "image", "folderShots"],
                  ["config", "sliders-horizontal", "folderConfig"],
                  ["logs", "scroll-text", "folderLogs"],
                ].filter(([sub]) => sub !== "config" || !isRust(d)) as [string, IconName, string][]
              }
            >
              {([sub, icon, key]) => (
                <button type="button" class="menu-item" onClick={() => openFolder(d.id, sub)}>
                  <Icon name={icon} />
                  <span class="truncate">{t(`instance.${key}`)}</span>
                </button>
              )}
            </For>
          </div>
        </Section>
      </aside>
    </div>
  );
}

/** Problems first, then updates. Nothing at all when everything is fine. */
function Attention() {
  const d = useInst();
  const [all, setAll] = createSignal(false);
  const shown = () => (all() ? d.problems() : d.problems().slice(0, 4));
  const search = useQuery("bisect.state", () => ({ instance: d.id }), { on: (e) => (e.type === "game" && e.state.instance === d.id) || (e.type === "contentChanged" && e.instance === d.id) });
  const empty = () => d.content() && !d.content()!.length;
  return (
    <>
      <Show when={search()?.phase === "testing"}>
        <div class="callout" data-tone="accent">
          <Icon name="scan-search" />
          <div class="grow">
            <b>{t("instance.bisectRunning")}</b>
            <div class="soft">{t("instance.bisectRunningBody", { count: search()!.suspectsLeft })}</div>
          </div>
          <Button size="s" onClick={() => navigate(d.at("logs/search"))}>
            {t("instance.continue")}
          </Button>
        </div>
      </Show>
      <Show when={d.problems().length || d.updatable().length}>
        <Section title={t("instance.attention")}>
          <div class="list">
            <For each={shown()}>{(p) => <ProblemRow p={p} />}</For>
            <Show when={d.problems().length > shown().length}>
              <button type="button" class="ins-problem ins-link" onClick={() => setAll(true)}>
                {t("instance.showMore", { count: d.problems().length - shown().length })}
              </button>
            </Show>
            <Show when={d.updatable().length}>
              <div class="ins-problem" data-tone="accent">
                <Icon name="download" />
                <span class="grow">{t("instance.updatesReady", { count: d.updatable().length })}</span>
                <Button size="s" tone="ghost" onClick={() => navigate(d.at("content/updates"))}>
                  {t("instance.whatsNew")}
                </Button>
                <Button size="s" tone="soft" onClick={() => ops.update(d)}>
                  {t("instance.updateAll")}
                </Button>
              </div>
            </Show>
          </div>
        </Section>
      </Show>
      <Show when={d.compat()?.verdict === "ready" && d.compat()!.mods > 0 && !d.problems().length}>
        <button type="button" class="list cmp-ready" onClick={() => navigate(d.at("compat"))}>
          <Icon name="shield-check" size={20} />
          <b>{t("check.v_ready")}</b>
          <span class="muted grow truncate">{t("check.readyShort", { mods: d.compat()!.mods })}</span>
          <Icon name="chevron-right" size={17} />
        </button>
      </Show>
      <Show when={empty() && d.inst().loader}>
        <div class="ins-start">
          <div class="grow">
            <b>{t("instance.emptyMods")}</b>
            <div class="muted">{t("instance.emptyModsBody")}</div>
          </div>
          <Button tone="soft" icon="compass" onClick={() => discover(d.id)}>
            {t("instance.browseMods")}
          </Button>
        </div>
      </Show>
    </>
  );
}

function Jump() {
  const d = useInst();
  const worlds = useQuery("worlds.list", () => ({ instance: d.id }), { on: (e) => e.type === "worldsChanged" && e.instance === d.id });
  const recent = createMemo(() => [...(worlds() ?? [])].sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0)).slice(0, 3));
  return (
    <Show when={recent().length}>
      <Section
        title={t("instance.worldsTitle")}
        end={
          <button type="button" class="ins-link" onClick={() => navigate(d.at("worlds"))}>
            {t("instance.seeAll", { count: worlds()!.length })}
          </button>
        }
      >
        <div class="jump">
          <For each={recent()}>
            {(w) => (
              <button type="button" class="jump-item" disabled={!!w.problem} onClick={() => play(d.id, { type: "world", folder: w.folder })} onContextMenu={(e) => openMenu(e, worldMenuOf(d.id, w.folder))}>
                <span class="tile-icon jump-icon">
                  <Icon name="globe" />
                  <img class="pixelated" src={assetUrl(`/world-icon/${encodeURIComponent(d.id)}/${encodeURIComponent(w.folder)}`)} width={40} height={40} alt="" loading="lazy" onError={(e) => e.currentTarget.remove()} />
                </span>
                <span class="grow">
                  <b class="truncate">{w.name}</b>
                  <span class="muted truncate" style={{ display: "block", "font-size": "var(--p-text-s)" }}>
                    {w.lastPlayed ? ago(w.lastPlayed) : t("instance.neverPlayed")}
                  </span>
                </span>
                <Icon name="play" class="go" />
              </button>
            )}
          </For>
        </div>
      </Section>
    </Show>
  );
}

function Shots() {
  const d = useInst();
  const shots = useQuery("screenshots.list", () => ({ instance: d.id, limit: 4 }), { on: ["screenshotsChanged"] });
  return (
    <Show when={shots()?.items.length}>
      <Section
        title={t("instance.shots")}
        end={
          <button type="button" class="ins-link" onClick={() => navigate(`/gallery?instance=${encodeURIComponent(d.id)}`)}>
            {t("instance.seeAll", { count: shots()!.total })}
          </button>
        }
      >
        <div class="ins-shots">
          <For each={shots()!.items}>
            {(s) => (
              <button type="button" aria-label={t("instance.shotOf", { when: date(s.takenAt) })} onClick={() => navigate(`/gallery?instance=${encodeURIComponent(d.id)}&open=${encodeURIComponent(s.file)}`)} onContextMenu={(e) => openMenu(e, shotMenu(s))}>
                <img src={assetUrl(`${s.url}${s.url.includes("?") ? "&" : "?"}w=320`)} alt="" loading="lazy" decoding="async" />
              </button>
            )}
          </For>
        </div>
      </Section>
    </Show>
  );
}

/** Markdown, edited where it is read. Saves on its own. */
function Notes() {
  const d = useInst();
  const [edit, setEdit] = createSignal(false);
  const [text, setText] = createSignal("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  const save = () => {
    clearTimeout(timer);
    timer = undefined;
    return call("instances.update", { id: d.id, notes: text() });
  };
  const start = () => {
    setText(d.inst().notes ?? "");
    setEdit(true);
  };
  onCleanup(() => timer && void save());
  return (
    <Section
      title={t("instance.notes")}
      end={
        <Show when={edit()} fallback={<Show when={d.inst().notes}><Button size="s" tone="ghost" icon="pencil" onClick={start}>{t("common.edit")}</Button></Show>}>
          <Button
            size="s"
            tone="soft"
            icon="check"
            onClick={async () => {
              await save();
              setEdit(false);
            }}
          >
            {t("common.done")}
          </Button>
        </Show>
      }
    >
      <Show
        when={edit()}
        fallback={
          <Show
            when={d.inst().notes}
            fallback={
              <button type="button" class="ins-notes-empty" onClick={start}>
                <Icon name="notebook-pen" />
                {t("instance.notesEmpty")}
              </button>
            }
          >
            <div class="ins-notes" onDblClick={start}>
              <Rich text={d.inst().notes!} />
            </div>
          </Show>
        }
      >
        <textarea
          class="field ins-notes-edit"
          value={text()}
          placeholder={t("instance.notesPlaceholder")}
          aria-label={t("instance.notes")}
          ref={(el) => setTimeout(() => el.focus())}
          onInput={(e) => {
            setText(e.currentTarget.value);
            clearTimeout(timer);
            timer = setTimeout(save, 700);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape" || (e.key === "Enter" && (e.ctrlKey || e.metaKey))) {
              void save();
              setEdit(false);
            }
          }}
        />
        <p class="hint" style={{ "margin-top": "6px" }}>
          {t("instance.notesHint")}
        </p>
      </Show>
    </Section>
  );
}

function Facts() {
  const d = useInst();
  const stats = useQuery("stats.instance", () => ({ instance: d.id }), { on: (e) => e.type === "game" && e.state.instance === d.id && e.state.phase === "exited" });
  const [usage, setUsage] = createSignal<number>();
  // Adding up thousands of files can wait until the page is on screen.
  const idle = setTimeout(() => void call("instances.diskUsage", { id: d.id }).then((u) => setUsage(u.instanceBytes), () => undefined), 900);
  onCleanup(() => clearTimeout(idle));
  const count = (k: string) => (isRust(d) ? d.rust()?.items.filter((i) => i.kind === (k === "shaderpack" ? "shader" : k)).length : undefined) ?? d.content()?.filter((i) => i.entry.kind === k).length ?? 0;
  const last = () => stats()?.recent[0];
  const rows = createMemo(() => {
    const out: [string, string, string?][] = [];
    if (last()) out.push([t("instance.f_last"), duration(last()!.activeSecs ?? 0), ago(last()!.startedAt)]);
    out.push([t("instance.f_total"), d.inst().playTimeSecs ? duration(d.inst().playTimeSecs!) : t("instance.f_none")]);
    if (stats()?.totals.startupMs) out.push([t("instance.f_startup"), t("common.seconds", { n: Math.round(stats()!.totals.startupMs! / 1000) })]);
    if (stats()?.fpsAvg) out.push([t("instance.f_fps"), num(stats()!.fpsAvg!)]);
    const parts = (["mod", "resourcepack", "shaderpack", "datapack"] as const).map((k) => [k, count(k)] as const).filter(([, n]) => n);
    for (const [k, n] of parts) out.push([t(`instance.kind_${k}`), num(n)]);
    out.push([t("instance.f_created"), date(d.inst().createdAt)]);
    return out;
  });
  return (
    <Section title={t("instance.facts")}>
      <dl class="ins-facts">
        <For each={rows()}>
          {([k, v, hint]) => (
            <div>
              <dt>{k}</dt>
              <dd class="num">
                {v}
                <Show when={hint}>
                  <span class="muted"> · {hint}</span>
                </Show>
              </dd>
            </div>
          )}
        </For>
        <div>
          <dt>{t("instance.f_size")}</dt>
          <dd class="num">
            <Show when={usage() !== undefined} fallback={<Skeleton h="14px" w="60px" />}>
              {bytes(usage()!)}
            </Show>
          </dd>
        </div>
      </dl>
    </Section>
  );
}
