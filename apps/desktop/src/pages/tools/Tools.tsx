import { type Component, lazy, Suspense } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../../lib/i18n";
import { navigate, segments } from "../../lib/router";
import { useCommands } from "../../shell/CommandPalette";
import { Skeleton } from "../../ui/kit";
import "./tools.css";

const TOOLS: Record<string, Component> = {
  "": lazy(() => import("./home/ToolsHome")),
  textures: lazy(() => import("./textures/Textures")),
  merge: lazy(() => import("./merge/Merge")),
  import: lazy(() => import("./import/Import")),
  sync: lazy(() => import("./sync/Sync")),
  storage: lazy(() => import("./storage/Storage")),
};

export default function Tools() {
  useCommands(() => [
    { id: "tool:merge", title: t("tools.merge.title"), words: "texture resource pack combine respack", group: t("shell.nav_tools"), icon: "layers", run: () => navigate("/tools/merge") },
    { id: "tool:textures", title: t("tools.tex.title"), words: "texture resource pack paint pixel editor create respack textura", group: t("shell.nav_tools"), icon: "paintbrush", run: () => navigate("/tools/textures") },
    { id: "tool:import", title: t("tools.import.title"), words: "prism curseforge modrinth multimc code", group: t("shell.nav_tools"), icon: "folder-input", run: () => navigate("/tools/import") },
    { id: "tool:sync", title: t("tools.sync.title"), words: "keybinds options share settings", group: t("shell.nav_tools"), icon: "folder-sync", run: () => navigate("/tools/sync") },
    { id: "tool:storage", title: t("tools.storage.title"), words: "disk space clean cache", group: t("shell.nav_tools"), icon: "hard-drive", run: () => navigate("/tools/storage") },
  ]);
  return (
    <div class="page tl" data-part="tools">
      <Suspense
        fallback={
          <div class="col">
            <Skeleton h="34px" w="240px" />
            <Skeleton h="220px" r="18px" />
            <Skeleton h="160px" r="18px" />
          </div>
        }
      >
        <Dynamic component={TOOLS[segments()[1] ?? ""] ?? TOOLS[""]!} />
      </Suspense>
    </div>
  );
}
