// What this instance has in common with others. Sharing lives in the tools; here people find out that it
// exists, and see who follows whom.
import { For, Show } from "solid-js";
import { ago, t } from "../../lib/i18n";
import { useRaw } from "../../lib/query";
import { navigate } from "../../lib/router";
import { instanceById, instances } from "../../lib/state";
import { InstanceIcon } from "../../ui/art";
import { Badge, Button, Icon } from "../../ui/kit";
import type { SyncGroup } from "../tools/api";
import { itemNames } from "../tools/sync/model";
import { useInst } from "./data";

const start = (id: string) => navigate(`/tools/sync/new?from=${encodeURIComponent(id)}`);

export function Shared() {
  const d = useInst();
  const groups = useRaw<SyncGroup[]>("sync.groups", () => ({}), { on: (e) => (e.type === "custom" && e.topic === "sync") || e.type === "instancesChanged", remember: true });
  const mine = () => groups()?.filter((g) => g.members.includes(d.id)) ?? [];
  const others = (g: SyncGroup) => g.members.filter((m) => m !== d.id && instanceById(m));
  return (
    <Show when={groups()}>
      <div class="ins-shared" data-part="instance-shared">
        <For
          each={mine()}
          fallback={
            <div class="ins-shared-offer">
              <Icon name="folder-sync" size={26} />
              <div class="grow">
                <b>{t("instance.sharedOffer")}</b>
                <p class="muted">{t(instances().length > 1 ? "instance.sharedOfferBody" : "instance.sharedAlone")}</p>
              </div>
              <Show when={instances().length > 1}>
                <Button tone="soft" icon="plus" onClick={() => start(d.id)}>
                  {t("instance.sharedStart")}
                </Button>
              </Show>
            </div>
          }
        >
          {(g) => (
            <button type="button" class="ins-shared-group" onClick={() => navigate(`/tools/sync/${encodeURIComponent(g.id)}`)}>
              <span class="ins-shared-who">
                <For each={others(g).slice(0, 4)}>{(m) => <InstanceIcon instance={instanceById(m)!} size={30} />}</For>
                <Show when={others(g).length > 4}>
                  <span class="muted">+{others(g).length - 4}</span>
                </Show>
              </span>
              <span class="grow">
                <b class="truncate">{others(g).length === 1 ? t("instance.sharedWith", { name: instanceById(others(g)[0]!)!.name }) : t("instance.sharedWithMany", { count: others(g).length })}</b>
                <span class="muted truncate">
                  {itemNames(g.items).join(", ")}
                  {g.lastSync ? ` · ${ago(g.lastSync)}` : ""}
                </span>
              </span>
              <Badge tone={g.mode === "live" && !g.paused ? "ok" : undefined}>{g.paused ? t("tools.sync.paused") : t(`tools.sync.badge_${g.mode}`)}</Badge>
              <Icon name="chevron-right" size={17} />
            </button>
          )}
        </For>
        <Show when={mine().length}>
          <button type="button" class="ins-link" onClick={() => start(d.id)}>
            {t("instance.sharedMore")}
          </button>
        </Show>
      </div>
    </Show>
  );
}
