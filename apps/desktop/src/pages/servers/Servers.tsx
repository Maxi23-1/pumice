import { lazy, Match, Suspense, Switch } from "solid-js";
import { t } from "../../lib/i18n";
import { navigate, segments } from "../../lib/router";
import { instances } from "../../lib/state";
import { useCommands } from "../../shell/CommandPalette";
import { Skeleton, Tabs } from "../../ui/kit";
import { addServer } from "./dialogs";
import { ServerList } from "./ServerList";
import "./servers.css";

const Find = lazy(() => import("./Find"));
const Hosting = lazy(() => import("./Hosting"));

type Tab = "saved" | "find" | "hosting";

export default function Page() {
  const tab = (): Tab => (["find", "hosting"].includes(segments()[1] ?? "") ? (segments()[1] as Tab) : "saved");
  useCommands(() => (instances().length ? [{ id: "servers:add", title: t("servers.addTitle"), group: t("shell.actions"), icon: "plus", run: () => addServer() }] : []));
  return (
    <div class="page">
      <header class="page-head">
        <h1>{t("servers.title")}</h1>
      </header>
      <Tabs
        value={tab()}
        label={t("servers.title")}
        onChange={(v) => navigate(v === "saved" ? "/servers" : `/servers/${v}`)}
        tabs={[
          { value: "saved", label: t("servers.tab_saved"), icon: "bookmark" },
          { value: "find", label: t("servers.tab_find"), icon: "radar" },
          { value: "hosting", label: t("servers.tab_hosting"), icon: "server-cog" },
        ]}
      />
      <div class="sv-body">
        <Suspense fallback={<Skeleton h="320px" r="var(--p-radius-l)" />}>
          <Switch fallback={<ServerList />}>
            <Match when={tab() === "find"}>
              <Find />
            </Match>
            <Match when={tab() === "hosting"}>
              <Hosting />
            </Match>
          </Switch>
        </Suspense>
      </div>
    </div>
  );
}
