// The live console. Lines are kept in plain arrays and only what is on screen is drawn, so a
// starting server that prints thousands of them stays smooth.
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { call, onEvent } from "../../../api/client";
import type { HostLogLine, LogLevel } from "../../../api/types";
import { copyText } from "../../../lib/files";
import { hasKey, num, t, time } from "../../../lib/i18n";
import { Button, MenuButton, Popover, SearchField, toast, toastError, VirtualList } from "../../../ui/kit";
import { redact } from "../../instance/logs/redact";
import type { TabProps } from "./Server";
import { isActive, isRunning } from "./shared";

const MAX = 20_000;
const ROW = 21;
const LEVELS = ["error", "warn", "info"] as const;
type Level = (typeof LEVELS)[number];
const levelOf = (l: LogLevel): Level => (l === "fatal" || l === "error" ? "error" : l === "warn" ? "warn" : "info");
/** What somebody typed here, as the core writes it into the log. */
const typed = (l: HostLogLine) => l.src === "console" && l.msg.startsWith("> ");

export default function Console(props: TabProps) {
  const id = props.server.id;
  let all: HostLogLine[] = [];
  let shown: HostLogLine[] = [];
  let last = 0;
  let scroller!: HTMLDivElement;
  const [version, setVersion] = createSignal(0);
  const [counts, setCounts] = createSignal<Record<Level, number>>({ error: 0, warn: 0, info: 0 });
  const [levels, setLevels] = createSignal<ReadonlySet<Level>>(new Set(LEVELS));
  const [text, setText] = createSignal("");
  const [follow, setFollow] = createSignal(true);
  const [picked, setPicked] = createSignal<[number, number]>();
  const [loaded, setLoaded] = createSignal(false);

  const test = createMemo(() => {
    const low = text().trim().toLowerCase();
    const on = levels();
    return (l: HostLogLine) => on.has(levelOf(l.level)) && (!low || l.msg.toLowerCase().includes(low) || !!l.src?.toLowerCase().includes(low));
  });
  const add = (lines: HostLogLine[]) => {
    const fresh = lines.filter((l) => l.n > last);
    if (!fresh.length) return;
    last = fresh.at(-1)!.n;
    all.push(...fresh);
    shown.push(...fresh.filter(test()));
    if (all.length > MAX) {
      all = all.slice(-Math.floor(MAX * 0.9));
      const first = all[0]!.n;
      shown = shown.filter((l) => l.n >= first);
    }
    setCounts((c) => {
      const out = { ...c };
      for (const l of fresh) out[levelOf(l.level)]++;
      return out;
    });
    setVersion((v) => v + 1);
  };
  createEffect(
    on(
      test,
      (f) => {
        shown = all.filter(f);
        setPicked();
        setVersion((v) => v + 1);
      },
      { defer: true },
    ),
  );
  onMount(() => {
    // Lines that arrive before the answer wait for it, so that nothing is out of order.
    let early: HostLogLine[] | undefined = [];
    onCleanup(
      onEvent((e) => {
        if (e.type !== "custom" || e.topic !== `serverLog:${id}`) return;
        const { lines } = e.payload as { lines: HostLogLine[] };
        early ? early.push(...lines) : add(lines);
      }),
    );
    call("hosting.log", { server: id })
      .then((r) => add(r.lines), toastError)
      .finally(() => {
        const waiting = early ?? [];
        early = undefined;
        add(waiting);
        setLoaded(true);
      });
  });

  const lines = () => (version(), shown);
  createEffect(() => {
    version();
    if (follow()) requestAnimationFrame(() => follow() && scroller && (scroller.scrollTop = scroller.scrollHeight));
  });
  // Moving up stops the following; reaching the end starts it again.
  let top = 0;
  const scrolled = () => {
    const now = scroller.scrollTop;
    if (scroller.scrollHeight - now - scroller.clientHeight < 40) setFollow(true);
    else if (now < top - 1) setFollow(false);
    top = now;
  };
  const selected = createMemo(() => {
    const r = picked();
    version();
    return r ? shown.filter((l) => l.n >= r[0] && l.n <= r[1]) : [];
  });
  const pick = (l: HostLogLine, more: boolean) => {
    const r = picked();
    setPicked(more && r ? [Math.min(r[0], l.n), Math.max(r[1], l.n)] : r && r[0] === l.n && r[1] === l.n ? undefined : [l.n, l.n]);
  };
  const plain = (list: HostLogLine[]) => list.map((l) => `[${time(l.t)}] [${l.src ? `${l.src}/` : ""}${l.level.toUpperCase()}] ${l.msg}`).join("\n");
  const copy = async (list: HostLogLine[], safe: boolean) => {
    await copyText(safe ? redact(plain(list)) : plain(list));
    toast({ tone: "ok", title: t("hosting.linesCopied", { count: list.length }), body: safe ? t("hosting.copiedSafe") : undefined });
  };
  const flip = (l: Level) =>
    setLevels((s) => {
      const out = new Set(s);
      out.has(l) ? out.delete(l) : out.add(l);
      return out;
    });
  const nothing = () => (!loaded() ? t("hosting.logLoading") : all.length ? t("common.noResults") : isActive(props.server) ? t("hosting.logWaiting") : t("hosting.logEmpty"));

  return (
    <div class="hst-console" data-part="hosting-console">
      <div class="hst-console-tools">
        <SearchField size="s" value={text()} onInput={setText} placeholder={t("hosting.logSearch")} fieldClass="hst-console-search" />
        <For each={LEVELS}>
          {(l) => (
            <button type="button" class="chip" aria-pressed={levels().has(l)} onClick={() => flip(l)}>
              {t(`hosting.level_${l}`)} <span class="num">{num(counts()[l])}</span>
            </button>
          )}
        </For>
        <span class="grow" />
        <MenuButton
          size="s"
          tone="ghost"
          icon="ellipsis"
          tip={t("common.more")}
          items={() => [
            { label: t("hosting.copySafe"), icon: "shield-check", disabled: !shown.length, onSelect: () => copy(shown, true) },
            { label: t("hosting.copyAll"), icon: "copy", disabled: !shown.length, onSelect: () => copy(shown, false) },
            { label: t("common.openFolder"), icon: "folder-open", onSelect: () => call("hosting.openFolder", { server: id }) },
          ]}
        />
      </div>
      <div class="hst-console-body">
        <div class="hst-lines" ref={scroller} onScroll={scrolled} tabindex={0} role="log" aria-label={t("hosting.tab_console")}>
          <Show when={lines().length} fallback={<p class="hst-lines-none">{nothing()}</p>}>
            <VirtualList items={lines()} rowHeight={ROW} overscan={12}>
              {(l) => (
                <div
                  class="hst-line"
                  data-level={levelOf(l.level)}
                  data-typed={typed(l) ? "" : undefined}
                  data-on={picked() && l.n >= picked()![0] && l.n <= picked()![1] ? "" : undefined}
                  onClick={(e) => pick(l, e.shiftKey)}
                >
                  <span class="num">{time(l.t)}</span>
                  <span>{typed(l) ? l.msg.slice(2) : l.msg}</span>
                </div>
              )}
            </VirtualList>
          </Show>
        </div>
        <Show when={!follow() && lines().length}>
          <Button
            class="hst-follow"
            size="s"
            tone="primary"
            icon="arrow-down"
            onClick={() => {
              setFollow(true);
              scroller.scrollTop = scroller.scrollHeight;
            }}
          >
            {t("hosting.toEnd")}
          </Button>
        </Show>
      </div>
      <Show when={selected().length}>
        <div class="hst-picked">
          <pre class="selectable mono">
            {selected()
              .slice(0, 200)
              .map((l) => l.msg)
              .join("\n")}
          </pre>
          <Button size="s" tone="ghost" icon="copy" tip={t("common.copy")} onClick={() => copy(selected(), false)} />
          <Button size="s" tone="ghost" icon="x" tip={t("common.close")} onClick={() => setPicked()} />
        </div>
      </Show>
      <CommandLine server={props.server} onSent={() => setFollow(true)} />
    </div>
  );
}

// ---- typing commands ----------------------------------------------------------------------------

const keyOf = (id: string) => `pumice.hosting.typed.${id}`;
function readHistory(id: string): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(keyOf(id)) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function CommandLine(props: { server: TabProps["server"]; onSent: () => void }) {
  const id = props.server.id;
  const running = () => isRunning(props.server);
  const [text, setText] = createSignal("");
  const [words, setWords] = createSignal<string[]>([]);
  const [active, setActive] = createSignal(-1);
  const [box, setBox] = createSignal<HTMLLabelElement>();
  let input!: HTMLInputElement;
  let history = readHistory(id);
  let at = history.length;
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));

  const close = () => {
    clearTimeout(timer);
    setWords([]);
    setActive(-1);
  };
  const type = (v: string) => {
    setText(v);
    at = history.length;
    setActive(-1);
    clearTimeout(timer);
    if (!v.trim()) return void setWords([]);
    timer = setTimeout(async () => {
      const list = await call("hosting.complete", { server: id, text: v }).catch(() => []);
      // Too late, or nothing left to complete.
      if (text() !== v || document.activeElement !== input) return;
      const end = v.split(" ").pop()!.replace(/^\//, "").toLowerCase();
      setWords(list.length === 1 && list[0]!.toLowerCase() === end ? [] : list.slice(0, 60));
    }, 70);
  };
  const take = (w: string) => {
    const cut = text().lastIndexOf(" ") + 1;
    input.focus();
    type(`${text().slice(0, cut)}${w} `);
  };
  const recall = (step: number) => {
    const next = Math.min(history.length, Math.max(0, at + step));
    if (next === at) return;
    at = next;
    setText(history[at] ?? "");
    setWords([]);
    queueMicrotask(() => input.setSelectionRange(input.value.length, input.value.length));
  };
  const send = async (line = text().trim()) => {
    if (!line) return;
    close();
    setText("");
    history = [...history.filter((h) => h !== line), line].slice(-100);
    at = history.length;
    try {
      localStorage.setItem(keyOf(id), JSON.stringify(history));
    } catch {
      /* only for comfort */
    }
    props.onSent();
    await call("hosting.command", { server: id, line }).catch((e) => {
      setText(line);
      toastError(e);
    });
  };
  const key = (e: KeyboardEvent) => {
    const n = words().length;
    const move = (d: number) => setActive((i) => (i < 0 ? (d > 0 ? 0 : n - 1) : (i + d + n) % n));
    if (e.key === "Enter") {
      if (active() >= 0) take(words()[active()]!);
      else void send();
    } else if (e.key === "Tab" && n && !e.shiftKey) take(words()[Math.max(0, active())]!);
    else if (e.key === "ArrowUp") n ? move(-1) : recall(-1);
    else if (e.key === "ArrowDown") n ? move(1) : recall(1);
    else return;
    e.preventDefault();
  };
  const quick = (line: string) => () => send(line);
  return (
    <form
      class="hst-command"
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <label class="field" ref={setBox}>
        <span class="hst-prompt" aria-hidden="true">
          &gt;
        </span>
        <input
          ref={input}
          type="text"
          spellcheck={false}
          autocomplete="off"
          class="mono"
          value={text()}
          disabled={!running()}
          placeholder={t(running() ? "hosting.commandHint" : "hosting.commandOff")}
          aria-label={t("hosting.command")}
          role="combobox"
          aria-expanded={words().length > 0}
          aria-autocomplete="list"
          aria-controls="hst-words"
          aria-activedescendant={active() >= 0 ? `hst-word-${active()}` : undefined}
          onInput={(e) => type(e.currentTarget.value)}
          onKeyDown={key}
          onBlur={() => setTimeout(() => document.activeElement !== input && close(), 120)}
        />
      </label>
      <Popover open={words().length > 0} onClose={close} anchor={box()} side="top" class="hst-words">
        <div role="listbox" id="hst-words" aria-label={t("hosting.suggestions")}>
          <For each={words()}>
            {(w, i) => (
              <button
                type="button"
                class="menu-item"
                role="option"
                tabindex={-1}
                id={`hst-word-${i()}`}
                aria-selected={i() === active()}
                data-active={i() === active() ? "" : undefined}
                ref={(b) =>
                  createEffect(() => {
                    if (i() === active()) b.scrollIntoView({ block: "nearest" });
                  })
                }
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => take(w)}
              >
                <b class="mono">{w}</b>
                <Show when={!text().trim().includes(" ") && hasKey(`hosting.cmd_${w}`)}>
                  <span class="end">{t(`hosting.cmd_${w}`)}</span>
                </Show>
              </button>
            )}
          </For>
        </div>
      </Popover>
      <MenuButton
        icon="zap"
        disabled={!running()}
        items={() => [
          { title: t("hosting.quickHint") },
          { label: t("hosting.quick_day"), icon: "sun", end: <code>time set day</code>, onSelect: quick("time set day") },
          { label: t("hosting.quick_night"), icon: "moon", end: <code>time set night</code>, onSelect: quick("time set night") },
          { label: t("hosting.quick_clear"), icon: "cloud-off", end: <code>weather clear</code>, onSelect: quick("weather clear") },
          { label: t("hosting.quick_list"), icon: "users", end: <code>list</code>, onSelect: quick("list") },
          { label: t("hosting.quick_save"), icon: "save", end: <code>save-all</code>, onSelect: quick("save-all") },
          {
            label: t("hosting.quick_say"),
            icon: "message-square",
            end: <code>say</code>,
            onSelect: () => {
              setTimeout(() => {
                setText("say ");
                input.focus();
              });
            },
          },
        ]}
      >
        {t("hosting.quick")}
      </MenuButton>
      <Button tone="primary" icon="arrow-up" type="submit" tip={t("hosting.send")} disabled={!running() || !text().trim()} />
    </form>
  );
}
