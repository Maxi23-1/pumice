import { createSignal, For, type JSX, Show } from "solid-js";
import { t } from "../../lib/i18n";
import { Button, Icon, type IconName, Switch } from "../../ui/kit";

export const Group = (props: { title: string; hint?: JSX.Element; end?: JSX.Element; bare?: boolean; children: JSX.Element }) => (
  <section class="set-group">
    <header class="row between">
      <div>
        <h2>{props.title}</h2>
        <Show when={props.hint}>
          <p>{props.hint}</p>
        </Show>
      </div>
      {props.end}
    </header>
    <Show when={props.bare} fallback={<div class="card">{props.children}</div>}>
      {props.children}
    </Show>
  </section>
);

/** Reorder and switch items on and off, by dragging or with the arrow buttons. */
export function OrderList<T extends string>(props: {
  items: { id: T; label: string; icon: IconName; on: boolean; fixed?: boolean }[];
  onOrder: (ids: T[]) => void;
  onToggle: (id: T, on: boolean) => void;
}) {
  const [drag, setDrag] = createSignal<T>();
  const move = (id: T, to: number) => {
    const ids = props.items.map((i) => i.id);
    const from = ids.indexOf(id);
    if (from === to || to < 0 || to >= ids.length) return;
    ids.splice(to, 0, ids.splice(from, 1)[0]!);
    props.onOrder(ids);
  };
  return (
    <div class="order" role="list">
      <For each={props.items}>
        {(it, i) => (
          <div
            class="order-item"
            role="listitem"
            draggable="true"
            data-off={it.on ? undefined : ""}
            data-drag={drag() === it.id ? "" : undefined}
            onDragStart={(e) => {
              setDrag(() => it.id);
              e.dataTransfer!.effectAllowed = "move";
              e.dataTransfer!.setData("text/plain", it.id);
            }}
            onDragOver={(e) => {
              if (!drag()) return;
              e.preventDefault();
              if (drag() !== it.id) move(drag()!, i());
            }}
            onDragEnd={() => setDrag()}
          >
            <Icon name="grip-vertical" />
            <Icon name={it.icon} />
            <span class="grow">{it.label}</span>
            <Button tone="ghost" size="s" icon="chevron-up" tip={t("settings.moveUp")} disabled={i() === 0} onClick={() => move(it.id, i() - 1)} />
            <Button tone="ghost" size="s" icon="chevron-down" tip={t("settings.moveDown")} disabled={i() === props.items.length - 1} onClick={() => move(it.id, i() + 1)} />
            <Switch checked={it.on} disabled={it.fixed} label={it.label} onChange={(v) => props.onToggle(it.id, v)} />
          </div>
        )}
      </For>
    </div>
  );
}
