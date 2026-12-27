import { t } from "../../lib/i18n";
import { HOME_SECTIONS, type HomeSection, type NavId, setUi, UI_DEFAULTS, ui, type WidgetId, WIDGETS } from "../../lib/state";
import { Button, type IconName, Segmented, Setting, Switch } from "../../ui/kit";
import { Group, OrderList } from "./parts";

const NAV_ICONS: Record<NavId, IconName> = { home: "house", discover: "compass", worlds: "globe", servers: "server", wardrobe: "shirt", gallery: "image", insights: "chart-line", tools: "wrench" };
const WIDGET_ICONS: Record<WidgetId, IconName> = { account: "user", running: "activity", servers: "server", shortcuts: "zap", stats: "chart-column", screenshot: "image" };
const HOME_ICONS: Record<HomeSection, IconName> = { hero: "gamepad-2", jump: "rocket", library: "library" };

export default function Layout() {
  const widgets = () => [...ui().panel.widgets, ...WIDGETS.filter((w) => !ui().panel.widgets.includes(w))];
  const sections = () => [...ui().home.sections, ...HOME_SECTIONS.filter((s) => !ui().home.sections.includes(s))];
  return (
    <>
      <Group title={t("shell.dock")}>
        <Setting title={t("settings.dockSide")}>
          <Segmented
            label={t("settings.dockSide")}
            value={ui().dock.side}
            onChange={(side) => void setUi({ dock: { side } })}
            options={(["left", "bottom", "top", "right"] as const).map((v) => ({ value: v, label: t(`shell.dock_${v}`), icon: `panel-${v}` as IconName }))}
          />
        </Setting>
        <Setting title={t("shell.labels")}>
          <Switch checked={ui().dock.labels} label={t("shell.labels")} onChange={(labels) => setUi({ dock: { labels } })} />
        </Setting>
        <Setting title={t("settings.dockPins")} hint={t("settings.dockPinsHint")}>
          <Switch checked={ui().dock.pins} label={t("settings.dockPins")} onChange={(pins) => setUi({ dock: { pins } })} />
        </Setting>
        <Setting title={t("settings.dockItems")} hint={t("settings.dragHint")} stack>
          <OrderList
            items={ui().dock.order.map((id) => ({ id, label: t(`shell.nav_${id}`), icon: NAV_ICONS[id], on: !ui().dock.hidden.includes(id), fixed: id === "home" }))}
            onOrder={(order) => void setUi({ dock: { order } })}
            onToggle={(id, on) => void setUi({ dock: { hidden: on ? ui().dock.hidden.filter((x) => x !== id) : [...ui().dock.hidden, id] } })}
          />
        </Setting>
      </Group>

      <Group title={t("shell.togglePanel")}>
        <Setting title={t("settings.panelShow")}>
          <Switch checked={ui().panel.open} label={t("settings.panelShow")} onChange={(open) => setUi({ panel: { open } })} />
        </Setting>
        <Setting title={t("settings.panelSide")}>
          <Segmented
            label={t("settings.panelSide")}
            value={ui().panel.side}
            onChange={(side) => void setUi({ panel: { side } })}
            options={[
              { value: "left", label: t("shell.dock_left"), icon: "panel-left" },
              { value: "right", label: t("shell.dock_right"), icon: "panel-right" },
            ]}
          />
        </Setting>
        <Setting title={t("settings.panelWidgets")} hint={t("settings.dragHint")} stack>
          <OrderList
            items={widgets().map((id) => ({ id, label: t(`settings.widget_${id}`), icon: WIDGET_ICONS[id], on: ui().panel.widgets.includes(id) }))}
            onOrder={(ids) => void setUi({ panel: { widgets: ids.filter((id) => ui().panel.widgets.includes(id)) } })}
            onToggle={(id, on) => void setUi({ panel: { widgets: on ? [...ui().panel.widgets, id] : ui().panel.widgets.filter((x) => x !== id) } })}
          />
        </Setting>
      </Group>

      <Group title={t("shell.nav_home")}>
        <Setting title={t("settings.homeSections")} hint={t("settings.dragHint")} stack>
          <OrderList
            items={sections().map((id) => ({ id, label: t(`settings.home_${id}`), icon: HOME_ICONS[id], on: ui().home.sections.includes(id), fixed: id === "library" }))}
            onOrder={(ids) => void setUi({ home: { sections: ids.filter((id) => ui().home.sections.includes(id)) } })}
            onToggle={(id, on) => void setUi({ home: { sections: on ? [...ui().home.sections, id] : ui().home.sections.filter((x) => x !== id) } })}
          />
        </Setting>
      </Group>
      <Button
        icon="rotate-ccw"
        style={{ "align-self": "flex-start" }}
        onClick={() => setUi({ dock: UI_DEFAULTS.dock, panel: UI_DEFAULTS.panel, home: UI_DEFAULTS.home, density: UI_DEFAULTS.density, scale: 1 })}
      >
        {t("settings.resetLayout")}
      </Button>
    </>
  );
}
