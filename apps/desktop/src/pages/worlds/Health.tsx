import { createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { WorldFix, WorldInfo } from "../../api/types";
import { t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { Button, ErrorNote, Icon, Skeleton, Spinner, toast } from "../../ui/kit";
import { dimensionName, worldPath } from "./shared";

export default function Health(props: { world: WorldInfo }) {
  const w = () => props.world;
  const at = () => ({ instance: w().instance, world: w().folder });
  const [deep, setDeep] = createSignal(false);
  const health = useQuery("worlds.health", () => ({ ...at(), deep: deep() }));
  const fixes = () => [...new Set((health()?.issues ?? []).map((i) => i.fix).filter((f): f is WorldFix => !!f))];
  const repair = async () => {
    const after = await call("worlds.repair", { ...at(), fixes: fixes() });
    health.set(after);
    toast(after.ok ? { tone: "ok", title: t("worlds.repaired") } : { tone: "warn", title: t("worlds.partlyRepaired") });
  };
  const ok = () => health()?.ok;
  return (
    <div class="col gap-l">
      <Show when={health.error()}>{(e) => <ErrorNote error={e()} retry={health.refetch} />}</Show>
      <Show when={health()} fallback={<Show when={!health.error()}><Skeleton h="150px" r="var(--p-radius-l)" /></Show>}>
        <section class="card wd-health" data-ok={ok() ? "" : undefined}>
          <span class="wd-pulse">
            <Icon name={ok() ? "shield-check" : "heart-pulse"} size={34} />
          </span>
          <div class="grow">
            <h2>{ok() ? t("worlds.healthy") : t("worlds.sick", { count: health()!.issues.length })}</h2>
            <p class="soft">{ok() ? t(deep() ? "worlds.healthyDeep" : "worlds.healthyBody") : fixes().length ? t("worlds.sickBody") : t("worlds.sickLost")}</p>
          </div>
          <Show when={fixes().length}>
            <Button size="l" tone="primary" icon="wrench" disabled={w().open} onClick={repair}>
              {t("worlds.repair")}
            </Button>
          </Show>
          <Show when={!ok() && !fixes().length}>
            <Button size="l" tone="primary" icon="history" onClick={() => navigate(worldPath(w(), "backups"))}>
              {t("worlds.tab_backups")}
            </Button>
          </Show>
        </section>
        <Show when={!ok()}>
          <div class="list">
            <For each={health()!.issues}>
              {(i) => (
                <div class="list-row">
                  <Icon name={i.serious ? "circle-alert" : "info"} class={i.serious ? "wd-bad" : "muted"} />
                  <div class="grow">
                    <b>{placeOf(i.path)}</b>
                    <span class="muted wl-small" style={{ display: "block" }}>
                      {tx(i.message)}
                    </span>
                  </div>
                  <span class="wl-small wd-fix">
                    <Show when={i.fix} fallback={t("worlds.noFix")}>
                      {t(`worlds.fix_${i.fix}`)}
                    </Show>
                  </span>
                </div>
              )}
            </For>
          </div>
          <p class="hint">{t("worlds.repairNote")}</p>
        </Show>
        <Show when={!deep() || health.loading()}>
          <div class="row">
            <Button icon="scan-search" disabled={deep()} onClick={() => void setDeep(true)}>
              {t("worlds.deepCheck")}
            </Button>
            <Show when={deep() && health.loading()} fallback={<span class="hint">{t("worlds.deepHint")}</span>}>
              <Spinner />
              <span class="hint">{t("worlds.deepRunning")}</span>
            </Show>
          </div>
        </Show>
      </Show>
    </div>
  );
}

/** Say what a file is instead of where it is. */
function placeOf(path: string): string {
  if (path === "level.dat") return t("worlds.file_level");
  if (/playerdata|players\//.test(path)) return t("worlds.file_player");
  const m = path.match(/(region|entities|poi)\/r\.(-?\d+)\.(-?\d+)\.mca$/);
  if (!m) return path.split("/").pop()!;
  const dim = path.match(/dimensions\/([^/]+)\/([^/]+)\//);
  const id = dim ? `${dim[1]}:${dim[2]}` : path.startsWith("DIM-1/") ? "minecraft:the_nether" : path.startsWith("DIM1/") ? "minecraft:the_end" : "minecraft:overworld";
  return t("worlds.file_region", { dimension: dimensionName(id), x: +m[2]! * 512 + 256, z: +m[3]! * 512 + 256 });
}
