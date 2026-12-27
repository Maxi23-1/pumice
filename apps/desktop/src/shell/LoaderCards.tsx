// The kinds of game to choose from, each with its mark.
import { For, Show } from "solid-js";
import type { LoaderKind } from "../api/types";
import { t } from "../lib/i18n";
import { LoaderIcon } from "../ui/loader-icon";
import { LOADERS } from "./loaders";
import "./create.css";

export type GameChoice = LoaderKind | "vanilla" | "horizon";

export function LoaderCards(props: {
  value: GameChoice;
  onPick: (v: GameChoice) => void;
  /** Whether there is a build for the chosen version. Undefined while that is not known. */
  available: (k: LoaderKind) => boolean | undefined;
  /** Offer the game rebuilt in Rust as well. */
  rust?: boolean;
}) {
  const off = (k: LoaderKind) => props.available(k) === false;
  return (
    <div class="create-loaders" role="radiogroup" aria-label={t("create.loader")}>
      <Kind id="vanilla" name={t("shell.vanilla")} hint={t("create.vanillaHint")} on={props.value === "vanilla"} pick={props.onPick} />
      <For each={LOADERS}>
        {(l) => <Kind id={l.id} name={l.name} hint={off(l.id) ? t("create.notAvailable") : t(`create.${l.id}Hint`)} on={props.value === l.id} off={off(l.id) && props.value !== l.id} pick={props.onPick} />}
      </For>
      <Show when={props.value === "optifine"}>
        <Kind id="optifine" name="OptiFine" hint="" on pick={props.onPick} />
      </Show>
      <Show when={props.rust}>
        <Kind id="horizon" name={t("create.rust")} hint={t("create.rustHint")} on={props.value === "horizon"} pick={props.onPick} />
      </Show>
    </div>
  );
}

const Kind = (p: { id: GameChoice; name: string; hint: string; on: boolean; off?: boolean; pick: (v: GameChoice) => void }) => (
  <button type="button" role="radio" aria-checked={p.on} disabled={p.off} onClick={() => p.pick(p.id)}>
    <LoaderIcon name={p.id} size={26} />
    <span class="grow">
      <b>{p.name}</b>
      <span class="muted">{p.hint}</span>
    </span>
  </button>
);
