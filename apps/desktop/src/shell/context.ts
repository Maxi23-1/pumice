// The right mouse button, everywhere. The web view has a menu of its own (reload, save picture as) that
// means nothing in an app. Things with a menu open it themselves; this is for all other places.
import { onCleanup, onMount } from "solid-js";
import { copyText } from "../lib/files";
import { t } from "../lib/i18n";
import { back, canBack, canForward, forward, navigate } from "../lib/router";
import { type MenuEntry, openMenu } from "../ui/kit";
import { openPalette } from "./CommandPalette";
import { openCreate } from "./create";

type Field = HTMLInputElement | HTMLTextAreaElement;
const TEXTUAL = /^(text|search|url|tel|email|password|number)$/;
const fieldAt = (el: Element): Field | undefined => {
  const f = el.closest<Field>("input, textarea") ?? el.closest("label")?.querySelector<Field>("input, textarea");
  return f && (f instanceof HTMLTextAreaElement || TEXTUAL.test(f.type)) ? f : undefined;
};

/** Edit like the keyboard does, so that Ctrl Z works and the page hears about it. */
function edit(f: Field, text: string) {
  f.focus();
  document.execCommand(text ? "insertText" : "delete", false, text);
}

function fieldMenu(f: Field): MenuEntry[] {
  // Fields for numbers do not tell what is selected.
  const chosen = f.type === "number" ? f.value : f.value.slice(f.selectionStart ?? 0, f.selectionEnd ?? 0);
  const fixed = f.readOnly || f.disabled;
  const secret = f.type === "password";
  return [
    { label: t("shell.cut"), icon: "scissors", disabled: !chosen || fixed || secret, onSelect: () => copyText(chosen).then(() => (f.type === "number" && f.select(), edit(f, ""))) },
    { label: t("common.copy"), icon: "copy", disabled: !chosen || secret, onSelect: () => copyText(chosen) },
    { label: t("shell.paste"), icon: "clipboard-paste", disabled: fixed, onSelect: async () => edit(f, await navigator.clipboard.readText()) },
    { separator: true },
    { label: t("shell.selectAll"), icon: "type", disabled: !f.value, onSelect: () => (f.focus(), f.select()) },
  ];
}

const pageMenu = (): MenuEntry[] => [
  { label: t("shell.back"), icon: "arrow-left", disabled: !canBack(), onSelect: back },
  { label: t("shell.forward"), icon: "arrow-right", disabled: !canForward(), onSelect: forward },
  { separator: true },
  { label: t("shell.newInstance"), icon: "plus", onSelect: () => openCreate() },
  { label: t("common.search"), icon: "search", onSelect: () => openPalette() },
  { label: t("shell.nav_settings"), icon: "settings", onSelect: () => navigate("/settings") },
];

export function useContextMenu() {
  // On the window: by then everything on the page had its turn.
  const show = (e: MouseEvent) => {
    if (e.defaultPrevented) return;
    const el = e.target as Element;
    const f = fieldAt(el);
    if (f) return openMenu(e, fieldMenu(f));
    const text = getSelection()?.toString();
    if (text) return openMenu(e, [{ label: t("common.copy"), icon: "copy", onSelect: () => copyText(text) }]);
    // On a menu, on a dialog and during the welcome there is nothing sensible to offer.
    if (el.closest(".popover, .dialog") || !document.querySelector(".app")) return e.preventDefault();
    openMenu(e, pageMenu());
  };
  onMount(() => {
    addEventListener("contextmenu", show);
    onCleanup(() => removeEventListener("contextmenu", show));
  });
}
