import { type JSX, Show } from "solid-js";
import { t } from "../../../lib/i18n";
import { Button } from "../../../ui/kit";

/** Head of a page inside a tab, with the way back. */
export const SubHead = (props: { title: string; hint?: string; back: () => void; children?: JSX.Element }) => (
  <div class="ins-subhead">
    <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={props.back} />
    <div class="grow">
      <h2>{props.title}</h2>
      <Show when={props.hint}>
        <p class="muted">{props.hint}</p>
      </Show>
    </div>
    {props.children}
  </div>
);
