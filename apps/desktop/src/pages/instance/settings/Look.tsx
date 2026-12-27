import { createMemo, createSignal, For } from "solid-js";
import { call } from "../../../api/client";
import type { Look as LookValue } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { instances } from "../../../lib/state";
import { CoverPicker, iconImage, iconName, setImage } from "../../../shell/looks";
import { ACCENTS, DEFAULT_SEED } from "../../../theme/palette";
import { InstanceIcon } from "../../../ui/art";
import { IconPicker } from "../../../ui/icon-picker";
import { Icon, Setting, TextField, toastError, tooltip } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { useInst } from "../data";

export default function Look() {
  const d = useInst();
  const i = d.inst;
  const look = () => i().look ?? {};
  const set = (patch: Partial<LookValue>) => call("instances.update", { id: d.id, look: { ...look(), ...patch } }).catch(toastError);
  const groups = createMemo(() => [...new Set(instances().map((x) => x.group).filter((g): g is string => !!g))].sort());
  const allTags = createMemo(() => [...new Set(instances().flatMap((x) => x.tags ?? []))].filter((x) => !i().tags?.includes(x)).sort());
  const [tag, setTag] = createSignal("");
  const addTag = (v: string) => {
    const name = v.trim();
    setTag("");
    if (name && !i().tags?.includes(name)) void call("instances.update", { id: d.id, tags: [...(i().tags ?? []), name] });
  };
  let custom!: HTMLInputElement;
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (
    <>
      <Group title={t("instance.iconTitle")}>
        <div class="ins-look">
          <InstanceIcon instance={i()} size={92} />
          <div class="grow">
            <IconPicker value={iconName(i())} image={iconImage(i())} onPick={(b) => void set({ icon: `block:${b}` })} onImage={(x) => void setImage(d.id, "icon", x).catch(toastError)} />
          </div>
        </div>
      </Group>
      <Group title={t("instance.bannerTitle")} hint={t("instance.bannerHint")}>
        <div class="ins-look">
          <div class="grow">
            <CoverPicker instance={i()} />
          </div>
        </div>
      </Group>
      <Group title={t("instance.colorTitle")} hint={t("instance.colorHint")}>
        <div class="ins-look">
          <div class="swatches" role="radiogroup" aria-label={t("instance.colorTitle")}>
            <button type="button" role="radio" aria-checked={!look().color} aria-label={t("instance.colorTheme")} ref={(el) => tooltip(el, () => t("instance.colorTheme"))} style={{ background: "var(--p-raise)", color: "var(--p-ink-2)" }} onClick={() => set({ color: null })}>
              <Icon name="palette" size={18} />
            </button>
            <For each={ACCENTS}>{(a) => <button type="button" role="radio" aria-checked={look().color === a.hex} aria-label={a.hex} style={{ background: a.hex }} onClick={() => set({ color: a.hex })} />}</For>
            <label style={{ background: look().color ?? "var(--p-accent)" }} data-on={look().color && !ACCENTS.some((a) => a.hex === look().color) ? "" : undefined}>
              <Icon name="pipette" size={18} />
              <input
                ref={custom}
                type="color"
                value={look().color ?? DEFAULT_SEED.accent}
                aria-label={t("instance.colorOwn")}
                onInput={() => {
                  clearTimeout(timer);
                  timer = setTimeout(() => void set({ color: custom.value }), 200);
                }}
              />
            </label>
          </div>
        </div>
      </Group>
      <Group title={t("instance.organise")}>
        <Setting title={t("shell.name")}>
          <TextField value={i().name} maxLength={64} aria-label={t("shell.name")} onCommit={(name) => name.trim() && void call("instances.update", { id: d.id, name }).catch(toastError)} fieldStyle={{ width: "260px" }} />
        </Setting>
        <Setting title={t("instance.group")} hint={t("instance.groupHint")}>
          <TextField value={i().group ?? ""} placeholder={t("common.none")} list="ins-groups" aria-label={t("instance.group")} onCommit={(group) => void call("instances.update", { id: d.id, group })} fieldStyle={{ width: "260px" }} />
          <datalist id="ins-groups">
            <For each={groups()}>{(g) => <option value={g} />}</For>
          </datalist>
        </Setting>
        <Setting title={t("instance.tags")} hint={t("instance.tagsHint")} stack>
          <div class="row wrap gap-s">
            <For each={i().tags ?? []}>
              {(x) => (
                <button type="button" class="chip" aria-label={t("instance.removeTag", { name: x })} onClick={() => void call("instances.update", { id: d.id, tags: i().tags!.filter((y) => y !== x) })}>
                  {x}
                  <Icon name="x" />
                </button>
              )}
            </For>
            <TextField
              size="s"
              icon="plus"
              value={tag()}
              onInput={setTag}
              onKeyDown={(e: KeyboardEvent) => {
                if (e.key === "Enter" || e.key === ",") {
                  e.preventDefault();
                  addTag(tag());
                }
              }}
              onCommit={addTag}
              placeholder={t("instance.addTag")}
              aria-label={t("instance.addTag")}
              fieldStyle={{ width: "150px" }}
            />
            <For each={allTags().slice(0, 6)}>
              {(x) => (
                <button type="button" class="chip" style={{ opacity: 0.7 }} onClick={() => addTag(x)}>
                  <Icon name="plus" />
                  {x}
                </button>
              )}
            </For>
          </div>
        </Setting>
      </Group>
    </>
  );
}
