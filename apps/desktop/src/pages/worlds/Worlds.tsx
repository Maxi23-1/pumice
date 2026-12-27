import { lazy, Show } from "solid-js";
import { t } from "../../lib/i18n";
import { segments } from "../../lib/router";
import { useCommands } from "../../shell/CommandPalette";
import { importWorld } from "./actions";
import { WorldList } from "./WorldList";
import "./worlds.css";

// The page of one world brings the map and the data editor, so it is its own chunk.
const World = lazy(() => import("./World"));

export default function Page() {
  useCommands(() => [{ id: "worlds:import", title: t("worlds.importTitle"), group: t("shell.actions"), icon: "folder-input", run: () => importWorld() }]);
  const at = () => (segments()[2] ? `${segments()[1]}\n${segments()[2]}` : undefined);
  return (
    <Show
      when={at()}
      keyed
      fallback={
        <div class="page">
          <header class="page-head">
            <div>
              <h1>{t("worlds.title")}</h1>
              <p>{t("worlds.subtitle")}</p>
            </div>
          </header>
          <WorldList />
        </div>
      }
    >
      {(k) => <World instance={k.split("\n")[0]!} folder={k.split("\n")[1]!} />}
    </Show>
  );
}
