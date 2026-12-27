import { createMemo, For, Show } from "solid-js";
import { t } from "../lib/i18n";
import { navigate, segments } from "../lib/router";
import { gameOf, instances, type NavId, setUi, ui } from "../lib/state";
import { InstanceIcon } from "../ui/art";
import { Icon, type IconName, openMenu, tooltip } from "../ui/kit";
import { instanceMenu } from "./actions";
import { openCreate } from "./create";

const ICONS: Record<NavId, IconName> = {
  home: "house",
  discover: "compass",
  worlds: "globe",
  servers: "server",
  wardrobe: "shirt",
  gallery: "image",
  insights: "chart-line",
  tools: "wrench",
};

export function Dock() {
  const here = createMemo(() => segments()[0] || "home");
  const items = () => ui().dock.order.filter((n) => !ui().dock.hidden.includes(n));
  const side = () => ({ left: "right", right: "left", bottom: "top", top: "bottom" } as const)[ui().dock.side];
  // Pinned instances first; without pins, the three played most recently.
  const pins = createMemo(() => {
    if (!ui().dock.pins) return [];
    const pinned = instances().filter((i) => i.pinned);
    return pinned.length ? pinned.slice(0, 12) : instances().filter((i) => i.lastPlayed).slice(0, 3);
  });
  const layoutMenu = (e: MouseEvent) =>
    openMenu(e, [
      { title: t("shell.dock") },
      ...(["left", "right", "top", "bottom"] as const).map((s) => ({
        label: t(`shell.dock_${s}`),
        checked: ui().dock.side === s,
        onSelect: () => setUi({ dock: { side: s } }),
      })),
      { separator: true },
      { label: t("shell.labels"), checked: ui().dock.labels, onSelect: () => setUi({ dock: { labels: !ui().dock.labels } }) },
      { label: t("shell.customize"), icon: "sliders-horizontal", onSelect: () => navigate("/settings/layout") },
    ]);
  const Item = (p: { id: string; icon: IconName; label: string; path: string }) => (
    <button
      type="button"
      class="dock-item"
      aria-current={here() === p.id ? "page" : undefined}
      aria-label={p.label}
      onClick={() => navigate(p.path)}
      ref={(el) => tooltip(el, () => (ui().dock.labels ? undefined : p.label), side)}
    >
      <Icon name={p.icon} />
      <Show when={ui().dock.labels}>
        <span class="truncate" style={{ "--n": [...p.label].length }}>
          {p.label}
        </span>
      </Show>
    </button>
  );
  return (
    <nav class="dock" data-part="dock" data-labels={ui().dock.labels} aria-label={t("shell.navigation")} onContextMenu={layoutMenu}>
      <For each={items()}>{(n) => <Item id={n} icon={ICONS[n]} label={t(`shell.nav_${n}`)} path={n === "home" ? "/" : `/${n}`} />}</For>
      <div class="dock-sep" />
      <div class="dock-pins" hidden={!pins().length}>
        <For each={pins()}>
          {(i) => (
            <button
              type="button"
              class="dock-pin"
              aria-label={i.name}
              aria-current={here() === "instance" && segments()[1] === i.id ? "page" : undefined}
              onClick={() => navigate(`/instance/${encodeURIComponent(i.id)}`)}
              onContextMenu={(e) => openMenu(e, instanceMenu(i))}
              ref={(el) => tooltip(el, () => i.name, side)}
            >
              <InstanceIcon instance={i} size={36} />
              <Show when={gameOf(i.id)}>
                <span class="dot" data-tone="ok" />
              </Show>
            </button>
          )}
        </For>
      </div>
      <button type="button" class="dock-item" style={{ "min-height": "46px" }} aria-label={t("shell.newInstance")} onClick={() => openCreate()} ref={(el) => tooltip(el, () => t("shell.newInstance"), side)}>
        <Icon name="plus" />
      </button>
      <div class="spring" />
      <Item id="settings" icon="settings" label={t("shell.nav_settings")} path="/settings" />
    </nav>
  );
}
