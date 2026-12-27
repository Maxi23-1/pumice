import { type Component, For, lazy, Suspense } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../../lib/i18n";
import { navigate, segments } from "../../lib/router";
import { Icon, type IconName, Skeleton } from "../../ui/kit";
import "./settings.css";

const SECTIONS: { id: string; icon: IconName; page: Component }[] = [
  { id: "general", icon: "settings-2", page: lazy(() => import("./General")) },
  { id: "appearance", icon: "palette", page: lazy(() => import("./Appearance")) },
  { id: "layout", icon: "layout-dashboard", page: lazy(() => import("./Layout")) },
  { id: "accounts", icon: "users", page: lazy(() => import("./Accounts")) },
  { id: "game", icon: "gamepad-2", page: lazy(() => import("./Game")) },
  { id: "java", icon: "coffee", page: lazy(() => import("./Java")) },
  { id: "network", icon: "download", page: lazy(() => import("./Network")) },
  { id: "plugins", icon: "puzzle", page: lazy(() => import("./Plugins")) },
  { id: "about", icon: "info", page: lazy(() => import("./About")) },
];

export default function Settings() {
  const current = () => SECTIONS.find((s) => s.id === segments()[1]) ?? SECTIONS[0]!;
  return (
    <div class="page set">
      <nav class="set-nav" aria-label={t("shell.nav_settings")} data-part="settings-nav">
        <h1>{t("shell.nav_settings")}</h1>
        <For each={SECTIONS}>
          {(s) => (
            <button type="button" class="menu-item" aria-current={current().id === s.id ? "page" : undefined} onClick={() => navigate(`/settings/${s.id}`)}>
              <Icon name={s.icon} />
              {t(`shell.set_${s.id}`)}
            </button>
          )}
        </For>
      </nav>
      <div class="set-body">
        <Suspense
          fallback={
            <div class="col">
              <Skeleton h="34px" w="220px" />
              <Skeleton h="180px" r="18px" />
              <Skeleton h="180px" r="18px" />
            </div>
          }
        >
          <Dynamic component={current().page} />
        </Suspense>
      </div>
    </div>
  );
}
