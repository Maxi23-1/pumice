// The exact list of what a sync changes, instance by instance.
import { createSignal, For, Show } from "solid-js";
import { t, tx } from "../../../lib/i18n";
import { instanceById } from "../../../lib/state";
import { InstanceIcon } from "../../../ui/art";
import { Button, Icon } from "../../../ui/kit";
import type { SyncChange, SyncReport } from "../api";
import { changeName, changeValue } from "./model";

const FIRST = 6;

export const Changes = (props: { report: Pick<SyncReport, "instances"> }) => (
  <div class="tg-changes">
    <For each={props.report.instances}>{(i) => <One row={i} />}</For>
  </div>
);

function One(props: { row: SyncReport["instances"][number] }) {
  const [shown, setShown] = createSignal(FIRST);
  const real = () => props.row.changes.filter((c) => !c.skipped);
  const left = () => props.row.changes.filter((c) => c.skipped);
  return (
    <section class="tg-change">
      <header>
        <Show when={instanceById(props.row.instance)}>{(i) => <InstanceIcon instance={i()} size={26} />}</Show>
        <b class="grow truncate">{props.row.name}</b>
        <span class="muted">{props.row.skipped ? "" : real().length ? t("tools.sync.changes", { count: real().length }) : t("tools.sync.same")}</span>
      </header>
      <Show when={props.row.skipped}>{(s) => <p class="tg-skip">{tx(s())}</p>}</Show>
      <ul>
        <For each={real().slice(0, shown())}>{(c) => <Line change={c} />}</For>
      </ul>
      <Show when={real().length > shown()}>
        <Button tone="ghost" size="s" onClick={() => void setShown((n) => n + 100)}>
          {t("tools.sync.moreChanges", { count: real().length - shown() })}
        </Button>
      </Show>
      <Show when={left().length}>
        <details class="tg-left">
          <summary>{t("tools.sync.leftOut", { count: left().length })}</summary>
          <ul>
            <For each={left().slice(0, 60)}>
              {(c) => (
                <li>
                  <span class="grow">
                    {changeName(c)}
                    <small class="muted">{tx(c.skipped)}</small>
                  </span>
                </li>
              )}
            </For>
          </ul>
        </details>
      </Show>
    </section>
  );
}

const Line = (props: { change: SyncChange }) => {
  const before = () => changeValue(props.change.key, props.change.before);
  const after = () => changeValue(props.change.key, props.change.after);
  return (
    <li>
      <Icon name={before() === undefined ? "plus" : after() === undefined ? "minus" : "pencil"} size={14} />
      <span class="grow truncate">{changeName(props.change)}</span>
      <span class="tg-values">
        <Show when={before() !== undefined && after() !== undefined} fallback={<span class="truncate">{after() ?? t("tools.sync.removed")}</span>}>
          <span class="muted truncate">{before()}</span>
          <Icon name="arrow-right" size={13} />
          <b class="truncate">{after()}</b>
        </Show>
      </span>
    </li>
  );
};
