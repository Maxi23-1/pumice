import { createEffect, createMemo, createSignal, For, type JSX, onCleanup, onMount, Show } from "solid-js";
import { Portal } from "solid-js/web";
import { t } from "../lib/i18n";
import { back, forward, navigate } from "../lib/router";
import { gameOf, instances, NAV, setUi, themes, ui } from "../lib/state";
import { InstanceIcon } from "../ui/art";
import { Icon, type IconName, Kbd, toastError } from "../ui/kit";
import { play, stop } from "./actions";
import { openCreate } from "./create";
import { isMac } from "./window";

export interface Command {
  id: string;
  title: string;
  /** Extra words that should find it. */
  words?: string;
  group: string;
  icon?: IconName;
  art?: () => JSX.Element;
  hint?: string;
  run: () => unknown;
}

const [isOpen, setOpen] = createSignal(false);
const [seed, setSeed] = createSignal("");
export const openPalette = (text = "") => {
  setSeed(text);
  setOpen(true);
};

// Pages and plugins add commands while they are mounted.
const [extra, setExtra] = createSignal<(() => Command[])[]>([]);
export function useCommands(source: () => Command[]) {
  setExtra((l) => [...l, source]);
  onCleanup(() => setExtra((l) => l.filter((s) => s !== source)));
}

function builtin(): Command[] {
  const list: Command[] = [];
  for (const i of instances()) {
    const running = gameOf(i.id);
    const art = () => <InstanceIcon instance={i} size={26} />;
    list.push({
      id: `play:${i.id}`,
      title: running ? t("shell.cmdStop", { name: i.name }) : t("shell.cmdPlay", { name: i.name }),
      words: `${i.mcVersion} ${i.loader?.kind ?? ""} ${(i.tags ?? []).join(" ")}`,
      group: t("shell.instances"),
      art,
      hint: i.mcVersion,
      run: () => (running ? stop(i.id) : play(i.id)),
    });
    list.push({ id: `open:${i.id}`, title: t("shell.cmdOpen", { name: i.name }), group: t("shell.instances"), art, run: () => navigate(`/instance/${encodeURIComponent(i.id)}`) });
  }
  const go: Record<string, IconName> = { home: "house", discover: "compass", worlds: "globe", servers: "server", wardrobe: "shirt", gallery: "image", insights: "chart-line", tools: "wrench" };
  for (const n of NAV) list.push({ id: `go:${n}`, title: t(`shell.nav_${n}`), group: t("shell.goTo"), icon: go[n], run: () => navigate(n === "home" ? "/" : `/${n}`) });
  for (const s of ["general", "appearance", "layout", "game", "java", "accounts", "network", "plugins", "about"])
    list.push({ id: `set:${s}`, title: `${t("shell.nav_settings")}: ${t(`shell.set_${s}`)}`, group: t("shell.goTo"), icon: "settings", run: () => navigate(`/settings/${s}`) });
  list.push(
    { id: "new", title: t("shell.newInstance"), words: "create add", group: t("shell.actions"), icon: "plus", hint: isMac ? "⌘ N" : "Ctrl N", run: () => openCreate() },
    { id: "import", title: t("shell.importPack"), words: "modpack mrpack zip code", group: t("shell.actions"), icon: "package-plus", run: () => openCreate("import") },
    { id: "panel", title: t("shell.togglePanel"), group: t("shell.actions"), icon: "panel-right", run: () => setUi({ panel: { open: !ui().panel.open } }) },
    { id: "mode", title: t("shell.toggleMode"), words: "dark light", group: t("shell.actions"), icon: "sun", run: () => setUi({ mode: document.documentElement.dataset.mode === "dark" ? "light" : "dark" }) },
  );
  for (const th of themes()) list.push({ id: `theme:${th.id}`, title: t("shell.cmdTheme", { name: th.name }), group: t("shell.actions"), icon: "palette", run: () => setUi({ theme: th.id }) });
  return list;
}

/** Subsequence match with bonuses for word starts and runs. Higher is better, 0 is no match. */
export function score(needle: string, text: string): number {
  if (!needle) return 1;
  const n = needle.toLowerCase();
  const h = text.toLowerCase();
  const at = h.indexOf(n);
  if (at >= 0) return 1000 - at * 2 - h.length * 0.2 + (at === 0 || h[at - 1] === " " ? 300 : 0);
  let i = 0;
  let total = 0;
  let run = 0;
  for (let j = 0; j < h.length && i < n.length; j++) {
    if (h[j] === n[i]) {
      run++;
      total += 6 + run * 4 + (j === 0 || h[j - 1] === " " ? 14 : 0);
      i++;
    } else run = 0;
  }
  return i === n.length ? total - h.length * 0.2 : 0;
}

export function CommandPalette() {
  onMount(() => {
    const key = (e: KeyboardEvent) => {
      const mod = isMac ? e.metaKey : e.ctrlKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        isOpen() ? setOpen(false) : openPalette();
      } else if (mod && e.key.toLowerCase() === "n") {
        e.preventDefault();
        openCreate();
      } else if (mod && e.key === ",") {
        e.preventDefault();
        navigate("/settings");
      } else if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        back();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        forward();
      }
    };
    const mouse = (e: MouseEvent) => {
      if (e.button === 3) back();
      if (e.button === 4) forward();
    };
    addEventListener("keydown", key);
    addEventListener("mouseup", mouse);
    onCleanup(() => {
      removeEventListener("keydown", key);
      removeEventListener("mouseup", mouse);
    });
  });
  return (
    <Show when={isOpen()}>
      <Portal>
        <Palette />
      </Portal>
    </Show>
  );
}

function Palette() {
  const [text, setText] = createSignal(seed());
  const [active, setActive] = createSignal(0);
  const all = createMemo(() => [...builtin(), ...extra().flatMap((f) => f())]);
  const results = createMemo(() => {
    const q = text().trim();
    const hits = all()
      .map((c) => ({ c, s: Math.max(score(q, c.title), c.words ? score(q, c.words) * 0.6 : 0) }))
      .filter((x) => x.s > 0);
    if (q) hits.sort((a, b) => b.s - a.s);
    const list = hits.slice(0, 40).map((x) => x.c);
    if (q.length > 1)
      list.push({ id: "search", title: t("shell.cmdSearch", { text: q }), group: t("shell.nav_discover"), icon: "package-search", run: () => navigate(`/discover?q=${encodeURIComponent(q)}`) });
    return list;
  });
  createEffect(() => {
    results();
    setActive(0);
  });
  const run = (c: Command | undefined) => {
    if (!c) return;
    setOpen(false);
    const r = c.run();
    if (r instanceof Promise) r.catch(toastError);
  };
  const key = (e: KeyboardEvent) => {
    const n = results().length;
    if (e.key === "ArrowDown") setActive((active() + 1) % n);
    else if (e.key === "ArrowUp") setActive((active() - 1 + n) % n);
    else if (e.key === "Enter") run(results()[active()]);
    else if (e.key === "Escape") setOpen(false);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <div class="scrim" onPointerDown={(e) => e.target === e.currentTarget && setOpen(false)}>
      <div class="palette" role="dialog" aria-label={t("shell.omni")} data-part="palette" onKeyDown={key}>
        <label>
          <Icon name="search" />
          <input
            ref={(el) => queueMicrotask(() => el.focus())}
            value={text()}
            onInput={(e) => setText(e.currentTarget.value)}
            placeholder={t("shell.omniLong")}
            spellcheck={false}
            role="combobox"
            aria-expanded="true"
          />
          <Kbd>Esc</Kbd>
        </label>
        <div class="results" role="listbox">
          <For each={results()} fallback={<div class="menu-title">{t("common.noResults")}</div>}>
            {(c, i) => (
              <>
                <Show when={!text().trim() && c.group !== results()[i() - 1]?.group}>
                  <div class="menu-title">{c.group}</div>
                </Show>
                <button
                  type="button"
                  class="menu-item"
                  role="option"
                  tabindex={-1}
                  aria-selected={i() === active()}
                  data-active={i() === active() ? "" : undefined}
                  ref={(b) => createEffect(() => i() === active() && b.scrollIntoView({ block: "nearest" }))}
                  onPointerMove={() => setActive(i())}
                  onClick={() => run(c)}
                >
                  <Show when={c.art} fallback={<Icon name={c.icon ?? "command"} />}>
                    {c.art!()}
                  </Show>
                  <span class="truncate">{c.title}</span>
                  <span class="end">{c.hint ?? (text().trim() ? c.group : "")}</span>
                </button>
              </>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
