// The log of one run. Lines arrive in batches and are kept in plain arrays: 100,000 of them must
// not cost more than what is on screen.
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { callRaw } from "../../../api/client";
import type { LogLevel, LogLine } from "../../../api/types";
import { copyText } from "../../../lib/files";
import { num, t, time } from "../../../lib/i18n";
import { onGameLog } from "../../../lib/state";
import { openFolder } from "../../../shell/actions";
import { Button, Empty, MenuButton, SearchField, toast, VirtualList } from "../../../ui/kit";
import type { LogPage } from "../api";
import type { InstData } from "../data";
import { redact } from "./redact";

const MAX = 100_000;
const LEVELS = ["error", "warn", "info", "debug"] as const;
type Level = (typeof LEVELS)[number];
const levelOf = (l: LogLevel): Level => (l === "fatal" ? "error" : l === "trace" ? "debug" : l);

interface Line extends LogLine {
  n: number;
}

export function LogView(props: { d: InstData; session: string; live: boolean }) {
  let all: Line[] = [];
  let shown: Line[] = [];
  let next = 0;
  const [version, setVersion] = createSignal(0);
  const [missing, setMissing] = createSignal(0);
  const [state, setState] = createSignal<"loading" | "ready" | "gone">("loading");
  const [counts, setCounts] = createSignal<Record<Level, number>>({ error: 0, warn: 0, info: 0, debug: 0 });
  const [levels, setLevels] = createSignal<ReadonlySet<Level>>(new Set(LEVELS));
  const [text, setText] = createSignal("");
  const [follow, setFollow] = createSignal(true);
  const [range, setRange] = createSignal<[number, number]>();
  let scroller!: HTMLDivElement;

  const test = createMemo(() => {
    const f = text().trim();
    const re = /^\/(.+)\/$/.exec(f);
    let match: (l: Line) => boolean = () => true;
    if (re) {
      try {
        const x = new RegExp(re[1]!, "i");
        match = (l) => x.test(l.msg);
      } catch {
        /* half-typed expression: show everything */
      }
    } else if (f) {
      const low = f.toLowerCase();
      match = (l) => l.msg.toLowerCase().includes(low) || !!l.src?.toLowerCase().includes(low);
    }
    const on = levels();
    return (l: Line) => on.has(levelOf(l.level)) && match(l);
  });

  const add = (lines: LogLine[]) => {
    if (!lines.length) return;
    const fresh = lines.map((l) => ({ ...l, n: ++next }));
    all.push(...fresh);
    const pass = fresh.filter(test());
    if (all.length > MAX) {
      all = all.slice(-Math.floor(MAX * 0.9));
      const first = all[0]!.n;
      shown = shown.filter((l) => l.n >= first);
    }
    shown.push(...pass);
    setCounts((c) => {
      const out = { ...c };
      for (const l of fresh) out[levelOf(l.level)]++;
      return out;
    });
    setVersion((v) => v + 1);
  };
  createEffect(
    on(test, (f) => {
      shown = all.filter(f);
      setRange();
      setVersion((v) => v + 1);
    }, { defer: true }),
  );

  onMount(async () => {
    // Lines that arrive while the first page loads wait their turn, and repeated ones are dropped.
    let early: LogLine[] | undefined = [];
    onCleanup(onGameLog(props.session, (l) => (early ? early.push(...l) : add(l))));
    try {
      const page = (await callRaw("game.log", { session: props.session })) as LogPage;
      setMissing(page.skipped);
      add(page.lines);
      const last = page.lines.at(-1);
      const same = last ? early.findLastIndex((l) => l.t === last.t && l.msg === last.msg) : -1;
      add(early.slice(same + 1));
      setState("ready");
    } catch {
      add(early);
      setState(props.live ? "ready" : "gone");
    }
    early = undefined;
  });

  const lines = () => (version(), shown);
  createEffect(() => {
    version();
    if (follow()) requestAnimationFrame(() => follow() && (scroller.scrollTop = scroller.scrollHeight));
  });
  // Moving up stops the following; reaching the end starts it again. Not being at the end is no sign
  // by itself: with many lines the page grows before the event of our own scroll arrives.
  let top = 0;
  const scrolled = () => {
    const now = scroller.scrollTop;
    if (scroller.scrollHeight - now - scroller.clientHeight < 40) setFollow(true);
    else if (now < top - 1) setFollow(false);
    top = now;
  };
  const selected = createMemo(() => {
    const r = range();
    version();
    return r ? shown.filter((l) => l.n >= r[0] && l.n <= r[1]) : [];
  });
  const pick = (l: Line, shift: boolean) => {
    const r = range();
    setRange(shift && r ? [Math.min(r[0], l.n), Math.max(r[1], l.n)] : r && r[0] === l.n && r[1] === l.n ? undefined : [l.n, l.n]);
  };
  const plain = (list: Line[]) => list.map((l) => `[${time(l.t)}] [${l.src ? `${l.src}/` : ""}${l.level.toUpperCase()}] ${l.msg}`).join("\n");
  const copy = async (safe: boolean) => {
    const list = selected().length > 1 ? selected() : shown;
    const s = plain(list);
    await copyText(safe ? redact(s) : s);
    toast({ tone: "ok", title: t("instance.logCopied", { count: list.length }), body: safe ? t("instance.logCopiedSafe") : undefined });
  };
  const flip = (l: Level) =>
    setLevels((s) => {
      const out = new Set(s);
      out.has(l) ? out.delete(l) : out.add(l);
      return out;
    });
  const jump = (dir: 1 | -1) => {
    const at = range()?.[0] ?? (dir > 0 ? 0 : Infinity);
    const errors = shown.filter((l) => levelOf(l.level) === "error" && !/^\s+at |^\s*\.\.\. \d+/.test(l.msg));
    const hit = dir > 0 ? errors.find((l) => l.n > at) : errors.findLast((l) => l.n < at);
    const to = hit ?? (dir > 0 ? errors[0] : errors.at(-1));
    if (!to) return;
    setFollow(false);
    setRange([to.n, to.n]);
    scroller.scrollTop = Math.max(0, shown.indexOf(to) * ROW - scroller.clientHeight / 3);
  };

  return (
    <Show
      when={state() !== "gone"}
      fallback={
        <Empty icon="scroll-text" title={t("instance.logGone")} actions={<Button icon="folder-open" onClick={() => openFolder(props.d.id, "logs")}>{t("instance.openLogs")}</Button>}>
          {t("instance.logGoneBody")}
        </Empty>
      }
    >
      <div class="ins-log" data-part="log">
        <div class="ins-log-tools">
          <SearchField size="s" value={text()} onInput={setText} placeholder={t("instance.logSearch")} fieldClass="ins-search" />
          <div class="row gap-s">
            <For each={LEVELS.filter((l) => l !== "debug" || counts().debug)}>
              {(l) => (
                <button type="button" class="chip" aria-pressed={levels().has(l)} onClick={() => flip(l)}>
                  {t(`instance.level_${l}`)} <span class="num">{num(counts()[l])}</span>
                </button>
              )}
            </For>
          </div>
          <span class="grow" />
          <Show when={counts().error}>
            <div class="btn-group">
              <Button size="s" icon="chevron-up" tip={t("instance.prevError")} onClick={() => jump(-1)} />
              <Button size="s" icon="chevron-down" tip={t("instance.nextError")} onClick={() => jump(1)} />
            </div>
          </Show>
          <Button size="s" tone="soft" icon="shield-check" tip={t("instance.copySafeTip")} onClick={() => copy(true)}>
            {t("instance.copySafe")}
          </Button>
          <MenuButton
            size="s"
            tone="ghost"
            icon="ellipsis"
            tip={t("common.more")}
            items={() => [
              { label: t("instance.copyAsIs"), icon: "copy", onSelect: () => copy(false) },
              { label: t("instance.openLogs"), icon: "folder-open", onSelect: () => openFolder(props.d.id, "logs") },
            ]}
          />
        </div>
        <Show when={missing()}>
          <div class="ins-log-note">{t("instance.logCut", { count: missing() })}</div>
        </Show>
        <div class="ins-log-body">
          <div class="ins-log-lines" ref={scroller} onScroll={scrolled} tabindex={0} aria-label={t("instance.tab_logs")}>
            <Show when={lines().length} fallback={<div class="ins-log-none">{state() === "loading" ? t("instance.logLoading") : all.length ? t("common.noResults") : t("instance.logWaiting")}</div>}>
              <VirtualList items={lines()} rowHeight={ROW} overscan={12}>
                {(l) => {
                  const on = () => !!range() && l.n >= range()![0] && l.n <= range()![1];
                  return (
                    <div class="ins-line" data-level={levelOf(l.level)} data-on={on() ? "" : undefined} onClick={(e) => pick(l, e.shiftKey)}>
                      <span class="num">{time(l.t)}</span>
                      <span>{l.msg}</span>
                    </div>
                  );
                }}
              </VirtualList>
            </Show>
          </div>
          <Show when={!follow() && lines().length}>
            <Button
              class="ins-follow"
              size="s"
              tone="primary"
              icon="arrow-down"
              onClick={() => {
                setFollow(true);
                scroller.scrollTop = scroller.scrollHeight;
              }}
            >
              {t(props.live ? "instance.follow" : "instance.toEnd")}
            </Button>
          </Show>
        </div>
        <Show when={selected().length}>
          <div class="ins-log-detail">
            <pre class="selectable mono">
              {selected()
                .slice(0, 200)
                .map((l) => l.msg)
                .join("\n")}
            </pre>
            <div class="row gap-s">
              <Button size="s" tone="ghost" icon="x" tip={t("common.close")} onClick={() => setRange()} />
              <Button
                size="s"
                tone="ghost"
                icon="copy"
                tip={t("common.copy")}
                onClick={async () => {
                  await copyText(plain(selected()));
                  toast({ tone: "ok", title: t("common.copied") });
                }}
              />
            </div>
          </div>
        </Show>
      </div>
    </Show>
  );
}

const ROW = 21;
