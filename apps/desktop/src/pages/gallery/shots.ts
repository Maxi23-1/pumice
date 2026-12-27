// Loading screenshots, and what can be done with them.
import { type Accessor, createEffect, createSignal, on, onCleanup } from "solid-js";
import { ApiError, call } from "../../api/client";
import type { Screenshot, ScreenshotQuery } from "../../api/types";
import { pickFolder } from "../../lib/files";
import { t } from "../../lib/i18n";
import { useEvent } from "../../lib/query";
import { instanceById } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { openFolder } from "../../shell/actions";
import { confirm, toast } from "../../ui/kit";
import { loadImage } from "../wardrobe/pixels";

export const keyOf = (s: Pick<Screenshot, "instance" | "file">) => `${s.instance}/${s.file}`;
const refs = (list: Screenshot[]) => list.map(({ instance, file }) => ({ instance, file }));

export interface Shots {
  items: Accessor<Screenshot[] | undefined>;
  total: Accessor<number>;
  error: Accessor<unknown>;
  reload: () => Promise<void>;
  /** Change the list at once, before the core confirms it. */
  patch: (keys: Set<string>, f: (s: Screenshot) => Screenshot) => void;
}

/** Every screenshot that fits the filter: a quick first page, then the rest in large ones. */
export function useShots(filter: () => ScreenshotQuery): Shots {
  const [items, setItems] = createSignal<Screenshot[]>();
  const [total, setTotal] = createSignal(0);
  const [error, setError] = createSignal<unknown>();
  let ticket = 0;

  const load = async (fresh: boolean) => {
    const mine = ++ticket;
    try {
      const all: Screenshot[] = [];
      for (;;) {
        const page = await call("screenshots.list", { ...filter(), offset: all.length, limit: all.length || !fresh ? 1000 : 200 });
        if (mine !== ticket) return;
        all.push(...page.items);
        const done = !page.items.length || all.length >= page.total;
        // A refresh waits for all pages, so that the list never gets shorter under the reader.
        if (fresh || done) {
          setTotal(page.total);
          setItems((old) => keep(old, all));
        }
        if (done) break;
      }
      setError();
    } catch (e) {
      if (mine === ticket) setError(e);
    }
  };
  createEffect(on(() => JSON.stringify(filter()), () => void load(true)));

  let timer: ReturnType<typeof setTimeout> | undefined;
  useEvent((e) => {
    if (e.type !== "screenshotsChanged") return;
    clearTimeout(timer);
    timer = setTimeout(() => void load(false), 120);
  });
  onCleanup(() => {
    ticket++;
    clearTimeout(timer);
  });
  return {
    items,
    total,
    error,
    reload: () => load(true),
    patch: (keys, f) => setItems((l) => l?.map((s) => (keys.has(keyOf(s)) ? f(s) : s))),
  };
}

/** Reuse the objects that did not change, so that their pictures stay mounted. */
function keep(old: Screenshot[] | undefined, next: Screenshot[]): Screenshot[] {
  if (!old?.length) return [...next];
  const known = new Map(old.map((s) => [keyOf(s), s]));
  return next.map((s) => {
    const o = known.get(keyOf(s));
    return o && JSON.stringify(o) === JSON.stringify(s) ? o : s;
  });
}

// ---- actions -------------------------------------------------------------------------------------

export async function setFavourite(shots: Shots, list: Screenshot[], favorite: boolean) {
  shots.patch(new Set(list.map(keyOf)), (s) => ({ ...s, favorite }));
  try {
    await call("screenshots.favorite", { items: refs(list), favorite });
  } catch (e) {
    void shots.reload();
    throw e;
  }
}

export const changeTags = (list: Screenshot[], add: string[], remove: string[]) => call("screenshots.tag", { items: refs(list), add, remove });

/** Resolves to whether they are gone. */
export async function removeShots(list: Screenshot[]): Promise<boolean> {
  const yes = await confirm({
    title: t("gallery.deleteTitle", { count: list.length }),
    body: t("gallery.deleteBody", { count: list.length }),
    confirm: t("shell.moveToTrash"),
    tone: "danger",
    icon: "trash-2",
  });
  if (!yes) return false;
  if (!(await toTrash("screenshots.delete", { items: refs(list) }))) return false;
  toast({ tone: "ok", title: t("gallery.deleted", { count: list.length }) });
  return true;
}

export async function exportShots(list: Screenshot[]) {
  const dest = await pickFolder(t("gallery.exportTitle"));
  if (!dest) return;
  const r = await call("screenshots.export", { items: refs(list), dest });
  toast({ tone: "ok", title: t("gallery.exported", { count: r.paths.length }) });
}

const pngOf = (s: Screenshot) =>
  loadImage(s.url).then(
    (img) =>
      new Promise<Blob>((resolve, reject) => {
        const c = Object.assign(document.createElement("canvas"), { width: img.naturalWidth, height: img.naturalHeight });
        c.getContext("2d")!.drawImage(img, 0, 0);
        c.toBlob((b) => (b ? resolve(b) : reject(new Error("The picture is too large"))), "image/png");
      }),
  );

export async function copyShot(s: Screenshot) {
  const png = pngOf(s);
  // The promise goes in right away: browsers only allow this during the click.
  await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]).catch(() => {
    throw new ApiError({ code: "denied", message: t("gallery.copyFailed") });
  });
  toast({ tone: "ok", title: t("gallery.copied") });
}

/** Whether this computer has a share window of its own. */
export const canShare = () => {
  try {
    return !!navigator.canShare?.({ files: [new File([""], "a.png", { type: "image/png" })] });
  } catch {
    return false;
  }
};
export async function shareShot(s: Screenshot) {
  const file = new File([await pngOf(s)], s.file, { type: "image/png" });
  await navigator.share({ files: [file] }).catch((e) => {
    // Closing that window is not an error.
    if ((e as Error).name !== "AbortError") throw e;
  });
}

export const showFolder = (s: Screenshot) => openFolder(s.instance, "screenshots");

export async function setBanner(s: Screenshot, instance: string) {
  // The method wants a full path, and the core tells where the instances are.
  const { instancesDir } = await call("app.info");
  await call("instances.setImage", { id: instance, slot: "banner", path: [instancesDir, s.instance, "minecraft", "screenshots", s.file].join("/") });
  toast({ tone: "ok", title: t("gallery.bannerSet", { name: instanceById(instance)?.name ?? instance }) });
}

/** Where it was taken, in words. */
export const placeOf = (s: Screenshot) => s.world ?? s.server ?? undefined;
