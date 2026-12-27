// Change the tags of one or many things. Used by the gallery and the wardrobe.
import { createMemo, createSignal, For, Show } from "solid-js";
import { t } from "../../lib/i18n";
import { Button, Dialog, Icon, TextField } from "../../ui/kit";

export interface TagChange {
  add: string[];
  remove: string[];
}

export function TagsDialog(props: {
  title: string;
  /** Tags of each thing that is being changed. */
  tags: string[][];
  /** Tags in use elsewhere, offered as shortcuts. */
  known: string[];
  onSave: (c: TagChange) => Promise<unknown>;
  onClose: () => void;
}) {
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const has = (list: string[], x: string) => list.some((y) => same(x, y));
  const [text, setText] = createSignal("");
  const [add, setAdd] = createSignal<string[]>([]);
  const [remove, setRemove] = createSignal<string[]>([]);
  const present = createMemo(() => {
    const n = new Map<string, number>();
    for (const x of props.tags.flat()) n.set(x, (n.get(x) ?? 0) + 1);
    return [...n].filter(([x]) => !has(remove(), x) && !has(add(), x));
  });
  const put = (raw: string) => {
    for (const x of raw.split(",").map((s) => s.trim().slice(0, 60)).filter(Boolean)) {
      setRemove(remove().filter((y) => !same(x, y)));
      if (!has(add(), x) && !props.tags.every((l) => has(l, x))) setAdd([...add(), x]);
    }
    setText("");
  };
  const drop = (x: string) => {
    setAdd(add().filter((y) => !same(x, y)));
    if (has(props.tags.flat(), x)) setRemove([...remove(), x]);
  };
  const offers = () => props.known.filter((x) => !has(add(), x) && !present().some(([y]) => same(x, y)) && x.toLowerCase().includes(text().trim().toLowerCase())).slice(0, 12);
  const save = async () => {
    if (text().trim()) put(text());
    if (add().length || remove().length) await props.onSave({ add: add(), remove: remove() });
    props.onClose();
  };
  const Tag = (p: { name: string; some?: string }) => (
    <span class="chip gl-tag" aria-pressed="true">
      {p.name}
      <Show when={p.some}>
        <span class="muted">{p.some}</span>
      </Show>
      <button type="button" aria-label={t("gallery.removeTag", { tag: p.name })} onClick={() => drop(p.name)}>
        <Icon name="x" size={14} />
      </button>
    </span>
  );
  return (
    <Dialog
      open
      width={460}
      title={props.title}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" onClick={save}>
            {t("common.save")}
          </Button>
        </>
      }
    >
      <div class="col">
        <TextField
          icon="tag"
          value={text()}
          maxLength={60}
          placeholder={t("gallery.newTag")}
          aria-label={t("gallery.newTag")}
          autofocus
          onInput={setText}
          onKeyDown={(e: KeyboardEvent) => {
            if (e.key === "Enter") {
              e.preventDefault();
              text().trim() ? put(text()) : void save();
            }
          }}
          end={
            <Show when={text().trim()}>
              <Button size="s" tone="ghost" icon="plus" tip={t("common.add")} onClick={() => put(text())} />
            </Show>
          }
        />
        <div class="row wrap gap-s">
          <For each={add()}>{(x) => <Tag name={x} />}</For>
          <For each={present()}>{([x, n]) => <Tag name={x} some={n < props.tags.length ? `${n}/${props.tags.length}` : undefined} />}</For>
          <Show when={!add().length && !present().length}>
            <span class="hint">{t("gallery.noTags")}</span>
          </Show>
        </div>
        <Show when={offers().length}>
          <div class="label">
            <span>{t("gallery.usedTags")}</span>
            <div class="row wrap gap-s">
              <For each={offers()}>
                {(x) => (
                  <button type="button" class="chip" onClick={() => put(x)}>
                    <Icon name="plus" />
                    {x}
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>
      </div>
    </Dialog>
  );
}
