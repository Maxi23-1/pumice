// What the overview and the worlds of a Rust Edition instance say that others do not.
import { Show } from "solid-js";
import { t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { gameOf, taskFor } from "../../../lib/state";
import { Button, Callout, Icon } from "../../../ui/kit";
import { useInst } from "../data";
import { failed, updatable, update } from "./model";
import { buildName } from "./Version";

/** Problems first, then news, then what to try. */
export function Attention() {
  const d = useInst();
  const status = useQuery("horizon.status");
  const bad = () => failed(d.rust());
  const locked = () => !!taskFor(d.id) || !!gameOf(d.id);
  return (
    <>
      <Show when={bad().length}>
        <Callout
          tone="warn"
          title={t("rust.failedTitle", { count: bad().length })}
          actions={
            <Button size="s" onClick={() => navigate(d.at("mods"))}>
              {t("rust.see")}
            </Button>
          }
        >
          {t("rust.failedBody", { mods: bad().map((m) => m.name).join(", ") })}
        </Callout>
      </Show>
      <Show when={d.rustState()?.heldBy.length}>
        <Callout tone="info" title={t("rust.heldTitle")} actions={<Button size="s" onClick={() => navigate(d.at("settings/version"))}>{t("rust.see")}</Button>}>
          {t("rust.heldBody", { mods: d.rustState()!.heldBy.join(", ") })}
        </Callout>
      </Show>
      <Show when={d.rustState()?.update}>
        {(b) => (
          <Callout tone="accent" icon="download" title={t("rust.updateReady", { build: buildName(b()) })}>
            {t("rust.updateReadyBody")}
          </Callout>
        )}
      </Show>
      <Show when={updatable(d.rust()).length}>
        <Callout
          tone="accent"
          icon="download"
          title={t("instance.updatesReady", { count: updatable(d.rust()).length })}
          actions={
            <Button size="s" tone="soft" disabled={locked()} onClick={() => update(d)}>
              {t("instance.updateAll")}
            </Button>
          }
        />
      </Show>
      <Show when={d.rust() && !d.rust()!.items.length}>
        <div class="ins-start">
          <div class="grow">
            <b>{t("rust.emptyTitle")}</b>
            <div class="muted">{t("rust.emptyBody")}</div>
          </div>
          <Button tone="soft" icon="compass" onClick={() => navigate(d.at("mods/browse"))}>
            {t("rust.browse")}
          </Button>
        </div>
      </Show>
      <Show when={status()}>
        {(s) => (
          <p class="muted rust-what">
            <Icon name="info" size={16} />
            <span>{tx(s().notice)}</span>
          </p>
        )}
      </Show>
    </>
  );
}

export const WorldsNote = () => (
  <div class="rust">
    <Callout tone="info" icon="shield-check" title={t("rust.worldsTitle")}>
      {t("rust.worldsBody")}
    </Callout>
  </div>
);
