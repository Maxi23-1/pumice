// How the game looks, set before it even starts. Everything else is in the menu of the game.
import { For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { HorizonPreset } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { gameOf } from "../../../lib/state";
import { ErrorNote, Icon, type IconName, Skeleton, toastError } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { useInst } from "../data";
import "./rust.css";

const PRESETS: [HorizonPreset, IconName][] = [
  ["fastest", "rocket"],
  ["fast", "zap"],
  ["balanced", "gauge"],
  ["quality", "sun"],
  ["ultra", "gem"],
];

export default function Graphics() {
  const d = useInst();
  const now = useQuery("horizon.graphics", () => ({ instance: d.id }), { on: (e) => e.type === "game" && e.state.instance === d.id && e.state.phase === "exited" });
  const set = (preset: HorizonPreset) => call("horizon.setGraphics", { instance: d.id, preset }).then(now.set, toastError);
  return (
    <Group title={t("rust.graphics")} hint={gameOf(d.id) ? t("rust.closeFirst") : t("rust.graphicsHint")} bare>
      <Show when={now()} fallback={<Show when={now.error()} fallback={<Skeleton h="190px" r="18px" />}><ErrorNote error={now.error()} retry={now.refetch} /></Show>}>
        <div class="rust-presets" role="radiogroup" aria-label={t("rust.graphics")}>
          <For each={PRESETS}>
            {([id, icon]) => (
              <button type="button" role="radio" class="card" data-hover aria-checked={now()!.preset === id} disabled={!!gameOf(d.id)} onClick={() => void set(id)}>
                <Icon name={icon} size={24} />
                <b>{t(`rust.preset_${id}`)}</b>
                <span class="muted">{t(`rust.preset_${id}Hint`)}</span>
              </button>
            )}
          </For>
        </div>
        <Show when={!now()!.preset && now()!.renderDistance}>
          <p class="muted">{t("rust.presetOwn")}</p>
        </Show>
      </Show>
    </Group>
  );
}
