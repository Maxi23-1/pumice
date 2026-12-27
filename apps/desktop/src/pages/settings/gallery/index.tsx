// The one entry point to the community themes: a button that opens the gallery, and the bar that
// stays while a theme is being tried on.
import { createSignal, lazy, onCleanup, Show, Suspense } from "solid-js";
import { Portal } from "solid-js/web";
import { call } from "../../../api/client";
import type { ThemeDetail } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { chooseTheme, setUi, ui } from "../../../lib/state";
import { Button, type Tone } from "../../../ui/kit";
import "./gallery.css";

const Gallery = lazy(() => import("./Gallery"));

/** A theme that was fetched to be looked at. `before` is where "go back" leads. */
export interface Trial {
  detail: ThemeDetail;
  before: { theme: string; accent: string | null };
  /** It was not on this computer before, so going back removes it again. */
  fresh: boolean;
}

export function GalleryButton(props: { size?: "s" | "m"; tone?: Tone }) {
  const [open, setOpen] = createSignal(false);
  const [trial, setTrial] = createSignal<Trial>();
  // Leaving the page keeps the theme: it is already in use and listed with the others.
  onCleanup(() => setTrial());

  const start = async (detail: ThemeDetail, fresh: boolean) => {
    const before = trial()?.before ?? { theme: ui().theme, accent: ui().accent };
    const old = trial();
    // The colour chosen for another theme would hide the one its author picked.
    if (ui().accent) await setUi({ accent: null });
    await chooseTheme(detail.theme.id);
    if (old?.fresh && old.detail.theme.id !== detail.theme.id) await call("themes.delete", { id: old.detail.theme.id });
    setTrial({ detail, before, fresh });
    setOpen(false);
  };
  const goBack = async () => {
    const x = trial()!;
    await setUi({ accent: x.before.accent });
    await chooseTheme(x.before.theme);
    if (x.fresh) await call("themes.delete", { id: x.detail.theme.id });
    setTrial();
    setOpen(true);
  };
  const facts = () => {
    const x = trial()!.detail.theme;
    return [x.author ? t("plugins.by", { author: x.author }) : t("plugins.noAuthor"), x.license ? t("plugins.gallery.license", { name: x.license }) : t("plugins.gallery.noLicense")].join(" · ");
  };
  return (
    <>
      <Button size={props.size ?? "s"} tone={props.tone} icon="store" onClick={() => void setOpen(true)}>
        {t("plugins.gallery.open")}
      </Button>
      <Show when={open()}>
        <Suspense>
          <Gallery onClose={() => setOpen(false)} onTry={start} trying={trial()?.detail.theme.id} />
        </Suspense>
      </Show>
      <Show when={trial() && !open()}>
        <Portal>
          <div class="tg-bar" role="region" aria-label={t("plugins.gallery.trying", { name: trial()!.detail.theme.name })}>
            <div class="grow">
              <b class="truncate">{t("plugins.gallery.trying", { name: trial()!.detail.theme.name })}</b>
              <span class="muted truncate">{facts()}</span>
            </div>
            <Button onClick={goBack}>{t("plugins.gallery.goBack")}</Button>
            <Button tone="primary" icon="check" onClick={() => void setTrial()}>
              {t("plugins.gallery.keep")}
            </Button>
          </div>
        </Portal>
      </Show>
    </>
  );
}
