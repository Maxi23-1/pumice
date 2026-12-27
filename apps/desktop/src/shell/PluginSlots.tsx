// Where plugins show up outside their own page. Their code is loaded only when a plugin is active,
// and only after the first page is on screen, so they cost nothing to everybody else.
import { createEffect, createSignal, lazy, onCleanup, onMount, Show, Suspense } from "solid-js";
import type { PluginContribution, PluginPanelLocation } from "../api/types";
import { useQuery } from "../lib/query";

const Panels = lazy(() => import("../pages/settings/plugins/PanelHost").then((m) => ({ default: m.PluginPanels })));
const Runtime = lazy(() =>
  import("../pages/settings/plugins/runtime").then((m) => ({
    default: () => {
      m.usePluginRuntime();
      return null;
    },
  })),
);

const [wanted, setWanted] = createSignal(false);
const [active, setActive] = createSignal<PluginContribution[]>([]);

/** Once, in the shell: commands and messages of plugins. */
export function PluginHost() {
  onMount(() => {
    const timer = setTimeout(() => setWanted(true), 1200);
    onCleanup(() => clearTimeout(timer));
  });
  const list = useQuery("plugins.contributions", () => (wanted() ? {} : undefined), { on: ["pluginsChanged"] });
  createEffect(() => setActive(list() ?? []));
  return (
    <Show when={active().length}>
      <Suspense>
        <Runtime />
      </Suspense>
    </Show>
  );
}

export function PluginSlot(props: { location: PluginPanelLocation }) {
  return (
    <Show when={active().some((c) => c.contributes.panels?.some((p) => p.location === props.location))}>
      <Suspense>
        <Panels location={props.location} />
      </Suspense>
    </Show>
  );
}
