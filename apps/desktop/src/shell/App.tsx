import { type Component, createEffect, createMemo, createSignal, ErrorBoundary, lazy, Match, onMount, Show, Suspense, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../lib/i18n";
import { location_, pathname, segments } from "../lib/router";
import { appSettings, boot, ui } from "../lib/state";
import { Button, ErrorNote, Overlays, Spinner } from "../ui/kit";
import { CommandPalette } from "./CommandPalette";
import { CreateHost } from "./create";
import { Dock } from "./Dock";
import { DropHost } from "./DropHost";
import { LooksHost } from "./looks";
import { useUpdateCheck } from "../lib/updates";
import { useContextMenu } from "./context";
import { useNotices } from "./notices";
import { PluginHost } from "./PluginSlots";
import { QuitDialog } from "./QuitDialog";
import { TitleBar } from "./TitleBar";
import { ready, watchRest } from "./window";
import Home from "../pages/home/Home";

// Every page except Home is its own chunk, fetched the first time it is opened.
const PAGES: Record<string, Component> = {
  "": Home,
  home: Home,
  discover: lazy(() => import("../pages/discover/Discover")),
  project: lazy(() => import("../pages/discover/Project")),
  instance: lazy(() => import("../pages/instance/InstancePage")),
  worlds: lazy(() => import("../pages/worlds/Worlds")),
  servers: lazy(() => import("../pages/servers/Servers")),
  wardrobe: lazy(() => import("../pages/wardrobe/Wardrobe")),
  gallery: lazy(() => import("../pages/gallery/Gallery")),
  insights: lazy(() => import("../pages/insights/Insights")),
  tools: lazy(() => import("../pages/tools/Tools")),
  settings: lazy(() => import("../pages/settings/Settings")),
};
const Onboarding = lazy(() => import("../pages/onboarding/Onboarding"));

export function App() {
  const [state, setState] = createSignal<"loading" | "ready" | "failed">("loading");
  const [failure, setFailure] = createSignal<unknown>();
  const start = async () => {
    try {
      await boot();
      setState("ready");
    } catch (e) {
      setFailure(e);
      setState("failed");
    }
    // Two frames: one for Solid to commit, one for the webview to paint. Then show the window. A window
    // that is still hidden can be left without frames for a while, so the clock may decide too.
    let shown = false;
    const show = () => shown || ((shown = true), void ready());
    requestAnimationFrame(() => requestAnimationFrame(show));
    setTimeout(show, 40);
  };
  onMount(start);
  onMount(watchRest);
  useContextMenu();
  return (
    <>
      <Switch>
        <Match when={state() === "failed"}>
          <main style={{ display: "grid", "place-items": "center", height: "100%", padding: "40px" }}>
            <div class="col" style={{ width: "min(560px, 100%)" }}>
              <ErrorNote error={failure()} />
              <Button tone="primary" icon="rotate-cw" onClick={start}>
                {t("common.retry")}
              </Button>
            </div>
          </main>
        </Match>
        <Match when={state() === "ready"}>
          <Show when={appSettings()?.onboarded || pathname().startsWith("/skip")} fallback={<Suspense><Onboarding /></Suspense>}>
            <Shell />
          </Show>
        </Match>
      </Switch>
      <QuitDialog />
      <Overlays />
    </>
  );
}

function Shell() {
  useNotices();
  useUpdateCheck();
  const page = createMemo(() => PAGES[segments()[0] ?? ""] ?? Home);
  const scrolls = new Map<string, number>();
  let scroller!: HTMLDivElement;
  let last = "";
  // Return to where the user was when going back to a page. The position is kept while scrolling:
  // by the time the address changes, the new page is already in place.
  createEffect(() => {
    const y = scrolls.get(location_()) ?? 0;
    last = location_();
    queueMicrotask(() => (scroller.scrollTop = y));
  });
  return (
    <div class="app" data-dock={ui().dock.side} data-part="app">
      <TitleBar />
      <Dock />
      <main class="main" data-part="main">
        <div class="scroll" ref={scroller} onScroll={() => scrolls.set(last, scroller.scrollTop)}>
          <ErrorBoundary
            fallback={(e, reset) => (
              <div class="page">
                <ErrorNote error={e} retry={reset} />
              </div>
            )}
          >
            <Suspense
              fallback={
                <div style={{ display: "grid", "place-items": "center", height: "60vh" }}>
                  <Spinner size={26} />
                </div>
              }
            >
              <Dynamic component={page()} />
            </Suspense>
          </ErrorBoundary>
        </div>
      </main>
      <DropHost />
      <CommandPalette />
      <CreateHost />
      <LooksHost />
      <PluginHost />
    </div>
  );
}
