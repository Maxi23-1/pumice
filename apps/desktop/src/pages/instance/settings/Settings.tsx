import { createMemo, For, type JSX, lazy, Show, Suspense } from "solid-js";
import { Dynamic } from "solid-js/web";
import { call } from "../../../api/client";
import type { Overrides } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { navigate, segments } from "../../../lib/router";
import { Button, Icon, type IconName, Setting, Skeleton } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import { isRust } from "../rust/tabs";
import "../../settings/settings.css";

const PAGES: { id: string; icon: IconName; component: ReturnType<typeof lazy> }[] = [
  { id: "look", icon: "palette", component: lazy(() => import("./Look")) },
  { id: "version", icon: "box", component: lazy(() => import("./Version")) },
  { id: "memory", icon: "memory-stick", component: lazy(() => import("./Memory")) },
  { id: "start", icon: "monitor", component: lazy(() => import("./Start")) },
  { id: "shared", icon: "folder-sync", component: lazy(() => import("./Shared")) },
  { id: "expert", icon: "code", component: lazy(() => import("./Expert")) },
  { id: "manage", icon: "wrench", component: lazy(() => import("./Manage")) },
];

/** Rust Edition has no Java, so nothing about memory and commands, but graphics of its own. */
const RUST_PAGES: typeof PAGES = PAGES.filter((p) => p.id !== "expert" && p.id !== "shared").map((p) =>
  p.id === "memory"
    ? { id: "graphics", icon: "sun", component: lazy(() => import("../rust/Graphics")) }
    : p.id === "version"
      ? { ...p, component: lazy(() => import("../rust/Version")) }
      : p,
);

export default function Settings() {
  const d = useInst();
  const pages = () => (isRust(d) ? RUST_PAGES : PAGES);
  const page = createMemo(() => pages().find((p) => p.id === segments()[3]) ?? pages()[0]!);
  return (
    <div class="set ins-set">
      <nav class="set-nav" aria-label={t("instance.tab_settings")}>
        <For each={pages()}>
          {(p) => (
            <button type="button" class="menu-item" aria-current={p.id === page().id ? "page" : undefined} onClick={() => navigate(d.at(`settings/${p.id}`))}>
              <Icon name={p.icon} />
              {t(`instance.set_${p.id}`)}
            </button>
          )}
        </For>
      </nav>
      <div class="set-body">
        <Suspense fallback={<Skeleton h="280px" r="18px" />}>
          <Dynamic component={page().component} />
        </Suspense>
      </div>
    </div>
  );
}

/** Change only what is given; the core replaces the whole set. */
export const override = (d: InstData, patch: Partial<Overrides>) => call("instances.update", { id: d.id, overrides: { ...d.inst().overrides, ...patch } });

/** A setting that follows the launcher until somebody changes it here. */
export function Follow(props: { title: string; hint?: JSX.Element; own: boolean; onReset: () => unknown; stack?: boolean; children: JSX.Element }) {
  return (
    <Setting
      title={props.title}
      stack={props.stack}
      hint={
        <>
          <Show when={props.hint}>
            <span class="ins-follow-hint">{props.hint}</span>
          </Show>
          <span class="ins-follows" data-own={props.own ? "" : undefined}>
            <span class="dot" data-tone={props.own ? "accent" : undefined} />
            {t(props.own ? "instance.ownValue" : "instance.followsGlobal")}
          </span>
        </>
      }
    >
      {props.children}
      <Show when={props.own}>
        <Button size="s" tone="ghost" icon="rotate-ccw" tip={t("instance.resetToGlobal")} onClick={() => props.onReset() as Promise<void>} />
      </Show>
    </Setting>
  );
}
