import { createMemo, createSignal, For, Show } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { Look as LookValue } from "../../../api/types";
import { pickFile } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { instances } from "../../../lib/state";
import { ACCENTS } from "../../../theme/palette";
import { Block, BLOCK_NAMES, InstanceIcon } from "../../../ui/art";
import { Button, Icon, Setting, TextField, toastError, tooltip } from "../../../ui/kit";
import { Landscape } from "../../../ui/landscape";
import { Group } from "../../settings/parts";
import { useInst } from "../data";
import { blockOf } from "../look";

const IMAGES = ["png", "jpg", "jpeg", "webp", "gif"];

export default function Look() {
  const d = useInst();
  const i = d.inst;
  const look = () => i().look ?? {};
  const set = (patch: Partial<LookValue>) => call("instances.update", { id: d.id, look: { ...look(), ...patch } }).catch(toastError);
  const image = async (slot: "icon" | "banner") => {
    const path = await pickFile({ title: t(slot === "icon" ? "instance.pickIcon" : "instance.pickBanner"), extensions: IMAGES });
    if (path) await call("instances.setImage", { id: d.id, slot, path });
  };
  const own = () => !!look().icon?.startsWith("file:") || !!look().icon?.startsWith("https:");
  const banner = () => (look().banner?.startsWith("file:") ? assetUrl(`/instance/${encodeURIComponent(d.id)}/${look().banner!.slice(5)}`) : undefined);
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
          <div class="grow col">
            <div class="ins-blocks" role="radiogroup" aria-label={t("instance.iconTitle")}>
              <For each={BLOCK_NAMES}>
                {(b) => (
                  <button type="button" role="radio" aria-checked={!own() && blockOf(i()) === b} aria-label={t(`instance.block_${b}`)} ref={(el) => tooltip(el, () => t(`instance.block_${b}`))} onClick={() => set({ icon: `block:${b}` })}>
                    <Block name={b} seed={d.id} size={38} />
                  </button>
                )}
              </For>
            </div>
            <div class="row gap-s">
              <Button size="s" icon="image-plus" onClick={() => image("icon")}>
                {t("instance.ownImage")}
              </Button>
              <Show when={own()}>
                <Button size="s" tone="ghost" icon="trash-2" onClick={() => call("instances.setImage", { id: d.id, slot: "icon", path: null }).then(() => undefined)}>
                  {t("instance.removeImage")}
                </Button>
              </Show>
            </div>
          </div>
        </div>
      </Group>
      <Group title={t("instance.bannerTitle")} hint={t("instance.bannerHint")}>
        <div class="ins-look">
          <div class="ins-banner">
            <Show when={banner()} fallback={<Landscape seed={d.id} block={blockOf(i())} night={document.documentElement.dataset.mode === "dark"} />}>
              {(b) => <img src={b()} alt="" />}
            </Show>
          </div>
          <div class="col gap-s">
            <Button size="s" icon="image-plus" onClick={() => image("banner")}>
              {t("instance.ownImage")}
            </Button>
            <Show when={banner()}>
              <Button size="s" tone="ghost" icon="undo-2" onClick={() => call("instances.setImage", { id: d.id, slot: "banner", path: null }).then(() => undefined)}>
                {t("instance.useLandscape")}
              </Button>
            </Show>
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
                value={look().color ?? "#f5b83d"}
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
