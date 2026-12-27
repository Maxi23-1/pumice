// The text under the name of a server, with the colours of the game and a picture of the result.
import { createEffect, createMemo, createSignal, For, on } from "solid-js";
import type { MotdSpan, ServerView } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { MotdView } from "../shared";
import { HostIcon } from "./shared";

// The sixteen colours that a code of the game can stand for. They are data, not part of a theme.
const CODES: Record<string, string> = {
  "0": "#000000", "1": "#0000aa", "2": "#00aa00", "3": "#00aaaa", "4": "#aa0000", "5": "#aa00aa", "6": "#ffaa00", "7": "#aaaaaa",
  "8": "#555555", "9": "#5555ff", a: "#55ff55", b: "#55ffff", c: "#ff5555", d: "#ff55ff", e: "#ffff55", f: "#ffffff",
};
const OFFERED = "fe6cd5b9a23784".split("");
const STYLES = { l: "bold", o: "italic", n: "underlined", m: "strikethrough", k: "obfuscated" } as const;

export function parseMotd(text: string): MotdSpan[] {
  const out: MotdSpan[] = [];
  let style: Omit<MotdSpan, "text"> = {};
  const push = (s: string) => s && out.push({ text: s, ...style });
  const parts = text.split(/§(.)/s);
  parts.forEach((p, i) => {
    if (i % 2 === 0) return void push(p);
    const c = p.toLowerCase();
    if (CODES[c]) style = { color: CODES[c] };
    else if (c === "r") style = {};
    else if (c in STYLES) style = { ...style, [STYLES[c as keyof typeof STYLES]]: true };
  });
  return out;
}

export function MotdField(props: { value: string; name: string; icon: Pick<ServerView, "id" | "icon">; onCommit: (v: string) => void }) {
  let el!: HTMLTextAreaElement;
  const [text, setText] = createSignal(props.value);
  // A memo reports real changes only: a refresh with the same text must not undo what is being typed.
  createEffect(on(createMemo(() => props.value), (v) => setText(v), { defer: true }));
  const spans = createMemo(() => parseMotd(text()));
  /** The game shows two lines and drops the rest. */
  const type = (v: string) => setText(v.split("\n").slice(0, 2).join("\n"));
  const insert = (code: string) => {
    const [from, to] = [el.selectionStart, el.selectionEnd];
    const v = text();
    const inside = v.slice(from, to);
    type(`${v.slice(0, from)}§${code}${inside}${inside ? "§r" : ""}${v.slice(to)}`);
    el.focus();
    queueMicrotask(() => el.setSelectionRange(from + 2, from + 2 + inside.length));
  };
  return (
    <div class="hst-motd">
      <div class="hst-motd-view">
        <HostIcon server={props.icon} size={52} />
        <div class="grow">
          <b class="truncate">{props.name}</b>
          <MotdView motd={{ plain: "", spans: spans() }} />
        </div>
      </div>
      <textarea
        ref={el}
        class="field"
        rows={2}
        spellcheck={false}
        value={text()}
        aria-label={t("hosting.motd")}
        onInput={(e) => {
          type(e.currentTarget.value);
          if (e.currentTarget.value !== text()) e.currentTarget.value = text();
        }}
        onBlur={() => text() !== props.value && props.onCommit(text())}
      />
      <div class="hst-swatches" role="group" aria-label={t("hosting.colors")}>
        <For each={OFFERED}>{(c) => <button type="button" style={{ background: CODES[c] }} aria-label={t("hosting.color", { code: c })} onPointerDown={(e) => e.preventDefault()} onClick={() => insert(c)} />}</For>
        <button type="button" class="hst-style" onPointerDown={(e) => e.preventDefault()} onClick={() => insert("l")} aria-label={t("hosting.bold")}>
          <b>B</b>
        </button>
        <button type="button" class="hst-style" onPointerDown={(e) => e.preventDefault()} onClick={() => insert("o")} aria-label={t("hosting.italic")}>
          <i>I</i>
        </button>
      </div>
    </div>
  );
}
