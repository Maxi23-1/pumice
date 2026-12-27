// The tabs of an instance, in order. The last ones go into a menu when there is little room. A tab is a lazy component that receives nothing: it reads the
// instance with `useInst()`. Add one here and give it a label under `instance.tab_<id>`.
import { type Component, lazy } from "solid-js";
import type { IconName } from "../../ui/kit";
import type { InstData } from "./data";

export interface InstanceTab {
  id: string;
  icon: IconName;
  component: Component;
  /** A small number next to the label. Zero shows nothing, undefined is not known yet. */
  badge?: (d: InstData) => number | undefined;
  /** Colour of the number. */
  tone?: "warn" | "accent";
}

export const TABS: InstanceTab[] = [
  { id: "overview", icon: "layout-dashboard", component: lazy(() => import("./Overview")) },
  { id: "content", icon: "blocks", component: lazy(() => import("./content/Content")), badge: (d) => (d.updates() ? d.updatable().length : undefined) },
  {
    id: "compat",
    icon: "shield-check",
    component: lazy(() => import("./compat/Compat")),
    badge: (d) => d.compat()?.findings.filter((f) => f.certainty !== "information").length,
    tone: "warn",
  },
  { id: "worlds", icon: "globe", component: lazy(() => import("./Worlds")) },
  { id: "settings", icon: "settings-2", component: lazy(() => import("./settings/Settings")) },
  { id: "logs", icon: "scroll-text", component: lazy(() => import("./logs/Logs")) },
  { id: "timeline", icon: "history", component: lazy(() => import("./Timeline")) },
  { id: "performance", icon: "gauge", component: lazy(() => import("./Performance")) },
  { id: "share", icon: "share-2", component: lazy(() => import("./Share")) },
];
