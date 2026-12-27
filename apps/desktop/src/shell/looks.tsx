// Icon and cover of an instance, changed from wherever it is seen.
import { createSignal, For, Show } from "solid-js";
import { assetUrl, call } from "../api/client";
import type { Instance, Screenshot } from "../api/types";
import { chooseImage, type OwnImage, ownImage } from "../lib/image";
import { t } from "../lib/i18n";
import { useQuery } from "../lib/query";
import { instanceById } from "../lib/state";
import { defaultBlock, InstanceIcon } from "../ui/art";
import { IconPicker } from "../ui/icon-picker";
import { Button, Dialog, Icon, toastError } from "../ui/kit";
import { COVERS, coverOf, coverUrl } from "../ui/landscape";

const [open, setOpen] = createSignal<{ what: "icon" | "cover"; id: string }>();
export const changeIcon = (id: string) => void setOpen({ what: "icon", id });
export const changeCover = (id: string) => void setOpen({ what: "cover", id });

type Look = NonNullable<Instance["look"]>;
export const setLook = (i: Instance, patch: Partial<Look>) => call("instances.update", { id: i.id, look: { ...(i.look ?? {}), ...patch } });
/** Store a picture somebody chose, as icon or cover. */
export const setImage = async (id: string, slot: "icon" | "banner", image: OwnImage) => {
  await call("instances.setImage", { id, slot, data: image.data });
  URL.revokeObjectURL(image.preview);
};
export const iconName = (i: Pick<Instance, "id" | "look">) => (i.look?.icon?.startsWith("block:") ? i.look.icon.slice(6) : i.look?.icon ? undefined : defaultBlock(i.id));
export const iconImage = (i: Pick<Instance, "id" | "look">) => (i.look?.icon?.startsWith("file:") ? assetUrl(`/instance/${encodeURIComponent(i.id)}/${encodeURIComponent(i.look.icon.slice(5))}`) : undefined);

export const LooksHost = () => (
  <Show when={open() && instanceById(open()!.id)}>
    {(i) => (
      <Dialog open width={open()!.what === "icon" ? 640 : 760} title={t(open()!.what === "icon" ? "shell.iconTitle" : "shell.coverTitle", { name: i().name })} onClose={() => setOpen()}>
        <Show when={open()!.what === "icon"} fallback={<CoverPicker instance={i()} />}>
          <div class="row" style={{ gap: "20px", "align-items": "flex-start" }}>
            <InstanceIcon instance={i()} size={104} />
            <div class="grow">
              <IconPicker value={iconName(i())} image={iconImage(i())} onPick={(b) => void setLook(i(), { icon: `block:${b}` }).catch(toastError)} onImage={(x) => void setImage(i().id, "icon", x).catch(toastError)} />
            </div>
          </div>
        </Show>
      </Dialog>
    )}
  </Show>
);

export function CoverPicker(props: { instance: Instance }) {
  const i = () => props.instance;
  const shots = useQuery("screenshots.list", () => ({ instance: i().id, limit: 8 }), { on: ["screenshotsChanged"] });
  const banner = () => i().look?.banner ?? "";
  const pick = (v: string | null) => void setLook(i(), { banner: v }).catch(toastError);
  const own = async () => {
    const f = await chooseImage();
    if (!f) return;
    try {
      await setImage(i().id, "banner", await ownImage(f, "banner"));
    } catch (e) {
      toastError(e);
    }
  };
  const shot = (s: Screenshot) => import("../pages/gallery/shots").then((g) => g.setBanner(s, i().id)).catch(toastError);
  return (
    <div class="col gap-l">
      <div class="cover-grid" role="radiogroup" aria-label={t("shell.covers")}>
        <button type="button" class="cover-own" onClick={own}>
          <Icon name="image-plus" size={22} />
          <span>{t("common.ownPhoto")}</span>
        </button>
        <Show when={banner().startsWith("file:")}>
          <button type="button" role="radio" aria-checked="true" aria-label={t("common.ownPhoto")}>
            <img src={assetUrl(`/instance/${encodeURIComponent(i().id)}/${encodeURIComponent(banner().slice(5))}`)} alt="" />
          </button>
        </Show>
        <For each={COVERS}>
          {(c) => (
            <button type="button" role="radio" aria-checked={!banner().startsWith("file:") && coverOf(i()) === c} aria-label={c} onClick={() => pick(`art:${c}`)}>
              <img src={coverUrl(c, true)} alt="" loading="lazy" decoding="async" />
            </button>
          )}
        </For>
      </div>
      <Show when={shots()?.items.length}>
        <div class="label">
          <span>{t("shell.coverShots")}</span>
          <div class="cover-grid">
            <For each={shots()!.items}>
              {(s) => (
                <button type="button" aria-label={s.file} onClick={() => void shot(s)}>
                  <img src={assetUrl(`${s.url}${s.url.includes("?") ? "&" : "?"}w=320`)} alt="" loading="lazy" decoding="async" />
                </button>
              )}
            </For>
          </div>
        </div>
      </Show>
      <Show when={banner()}>
        <Button size="s" tone="ghost" icon="undo-2" style={{ "align-self": "flex-start" }} onClick={() => pick(null)}>
          {t("shell.coverAuto")}
        </Button>
      </Show>
    </div>
  );
}
