// Add, on its way, there. The same button in the catalogue and on the page of a mod.
import { Match, Show, Switch } from "solid-js";
import type { HorizonHit } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { gameOf, taskFor } from "../../../lib/state";
import { Button, Icon, Spinner } from "../../../ui/kit";
import { useInst } from "../data";
import { add, createPack, isAdding } from "./model";

export function AddButton(props: { hit: HorizonHit; size?: "s" | "l" }) {
  const d = useInst();
  const h = () => props.hit;
  const pack = () => h().kind === "modpack";
  const have = () => d.rust()?.items.find((m) => m.id === h().id && m.kind === h().kind);
  const working = () => isAdding(pack() ? "" : d.id, h().id);
  return (
    <Switch
      fallback={
        <Button
          size={props.size}
          tone={props.size === "l" ? "primary" : "soft"}
          icon="plus"
          disabled={!pack() && (!!taskFor(d.id) || !!gameOf(d.id))}
          tip={pack() ? t("rust.packHint") : gameOf(d.id) ? t("rust.closeFirst") : undefined}
          onClick={() => void (pack() ? createPack(h()) : add(d, h()))}
        >
          {pack() ? t("rust.packCreate") : t("common.add")}
        </Button>
      }
    >
      <Match when={working()}>
        <span class="rust-have" role="status">
          <Spinner size={16} />
          {t("rust.adding")}
        </span>
      </Match>
      <Match when={!pack() && have()}>
        {(m) => (
          <span class="rust-have" data-tone={m().state === "failed" ? "danger" : "ok"}>
            <Icon name={m().state === "failed" ? "circle-alert" : "check"} size={16} />
            <Show when={m().state !== "failed"} fallback={t("rust.state_failed")}>
              {m().enabled ? t("rust.have") : t("rust.haveOff")}
            </Show>
          </span>
        )}
      </Match>
    </Switch>
  );
}
