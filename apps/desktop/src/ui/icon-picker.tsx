// Choosing a picture for an instance: many built-in ones, any background, or a photo of one's own.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { chooseImage, type OwnImage, ownImage, pastedImage } from "../lib/image";
import { t } from "../lib/i18n";
import { Block, BLOCK_NAMES, splitIcon, type Tone, TONES } from "./art";
import { Button, Icon, toastError } from "./kit";

export function IconPicker(props: {
  /** `sword` or `sword@night`. Undefined while a photo is in use. */
  value: string | undefined;
  onPick: (icon: string) => void;
  /** Without it only the built-in pictures are offered. */
  onImage?: (image: OwnImage) => void;
  /** Address of the photo in use. */
  image?: string;
}) {
  const [over, setOver] = createSignal(false);
  const now = () => splitIcon(props.value ?? "meadow");
  const use = async (f: Blob | undefined) => {
    if (!f) return;
    try {
      props.onImage?.(await ownImage(f, "icon"));
    } catch {
      toastError(new Error(t("common.badPicture")));
    }
  };
  const paste = (e: ClipboardEvent) => {
    const f = pastedImage(e);
    if (f && props.onImage) void use(f);
  };
  onMount(() => {
    addEventListener("paste", paste);
    onCleanup(() => removeEventListener("paste", paste));
  });
  return (
    <div class="icon-picker">
      <div class="icon-grid" role="radiogroup" aria-label={t("common.icon")}>
        <Show when={props.onImage}>
          <button
            type="button"
            class="icon-own"
            data-on={props.image ? "" : undefined}
            data-over={over() ? "" : undefined}
            aria-label={t("common.ownPhoto")}
            title={t("common.ownPhotoHint")}
            onClick={async () => use(await chooseImage())}
            onDragOver={(e) => (e.preventDefault(), setOver(true))}
            onDragLeave={() => setOver(false)}
            onDrop={(e) => (e.preventDefault(), setOver(false), void use(e.dataTransfer?.files[0]))}
          >
            <Show when={props.image} fallback={<Icon name="image-plus" size={20} />}>
              {(src) => <img src={src()} alt="" />}
            </Show>
          </button>
        </Show>
        <For each={BLOCK_NAMES}>
          {(b) => (
            <button type="button" role="radio" aria-checked={!!props.value && now().icon === b} aria-label={b} onClick={() => props.onPick(b)}>
              <Block name={props.value && now().icon === b ? props.value : b} size={44} />
            </button>
          )}
        </For>
      </div>
      <Show when={props.value}>
        <div class="icon-tones" role="radiogroup" aria-label={t("common.background")}>
          <For each={Object.entries(TONES) as [Tone, [string, string]][]}>
            {([id, c]) => <button type="button" role="radio" aria-checked={now().tone === id} aria-label={id} style={{ "background-image": `linear-gradient(${c.join(",")})` }} onClick={() => props.onPick(`${now().icon}@${id}`)} />}
          </For>
        </div>
      </Show>
    </div>
  );
}

export const PhotoButton = (props: { onImage: (i: OwnImage) => void; slot: "icon" | "banner"; label: string }) => (
  <Button
    size="s"
    icon="image-plus"
    onClick={async () => {
      const f = await chooseImage();
      if (f) await ownImage(f, props.slot).then(props.onImage, () => toastError(new Error(t("common.badPicture"))));
    }}
  >
    {props.label}
  </Button>
);
