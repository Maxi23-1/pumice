// "Your servers": /servers/hosting shows the list, /servers/hosting/<id>/<tab> one server.
import { lazy, Show, Suspense } from "solid-js";
import { t } from "../../lib/i18n";
import { segments } from "../../lib/router";
import { useCommands } from "../../shell/CommandPalette";
import { Skeleton } from "../../ui/kit";
import { createServer } from "./hosting/create";
import { HostList } from "./hosting/List";
import { useTunnels } from "./hosting/shared";
import "./hosting/hosting.css";

const Server = lazy(() => import("./hosting/Server"));

export default function Hosting() {
  useTunnels();
  useCommands(() => [{ id: "hosting:create", title: t("hosting.create"), group: t("shell.actions"), icon: "plus", run: () => createServer() }]);
  return (
    <Show when={segments()[2]} keyed fallback={<HostList />}>
      {(id) => (
        <Suspense fallback={<Skeleton h="230px" r="var(--p-radius-l)" />}>
          <Server id={id} />
        </Suspense>
      )}
    </Show>
  );
}
