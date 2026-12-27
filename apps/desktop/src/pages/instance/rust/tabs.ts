// The tabs and settings pages of a Rust Edition instance. What only makes sense for the Java Edition is
// not here: Java, memory, loaders, performance flags, and sharing or going back by lists of Java mods.
import { lazy } from "solid-js";
import type { InstData } from "../data";
import { type InstanceTab, TABS } from "../tabs";
import { updatable } from "./model";

export const isRust = (d: InstData) => d.inst().game === "horizon";

const RUST: InstanceTab[] = [
  ...TABS.filter((x) => x.id === "overview"),
  { id: "mods", icon: "blocks", component: lazy(() => import("./Mods")), badge: (d) => (d.rust() ? updatable(d.rust()).length : undefined) },
  ...TABS.filter((x) => ["worlds", "logs", "settings"].includes(x.id)),
];

export const tabsOf = (d: InstData) => (isRust(d) ? RUST : TABS);
/** Other pages know the tab of the mods as `content`. */
export const tabOf = (d: InstData, id: string | undefined) => {
  const list = tabsOf(d);
  return list.find((x) => x.id === (list === RUST && id === "content" ? "mods" : id)) ?? list[0]!;
};
