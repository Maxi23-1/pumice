// Skins that people share: one endless list per search, kept while the app is open.
import { type Accessor, createSignal } from "solid-js";
import { call } from "../../api/client";
import type { CatalogueSkin, SkinCategory, SkinSite, SkinSort } from "../../api/types";
import { t } from "../../lib/i18n";
import { navigate } from "../../lib/router";

export const CATEGORIES: SkinCategory[] = ["girls", "boys", "anime", "fantasy", "knights", "heroes", "animals", "cute", "hoodies", "gaming", "horror", "robots", "mobs", "christmas"];
/** Names of the sites are the same in every language. */
export const SITES: Record<Exclude<SkinSite, "player">, string> = { photo2skin: "Photo2Skin", mcSkinsFree: "MC Skins Free", mineskin: "MineSkin" };

export interface Search {
  query: string;
  category?: SkinCategory;
  sort: SkinSort;
  site?: SkinSite;
}

export interface Finder {
  skins: Accessor<CatalogueSkin[]>;
  busy: Accessor<boolean>;
  done: Accessor<boolean>;
  error: Accessor<unknown>;
  /** Fetch the next page. Also tries again after an error. */
  more: () => void;
}

const LIMIT = 20;
const kept = new Map<string, Finder>();

/** Going back to a search shows what was there, without asking again. */
export function finder(s: Search): Finder {
  const key = JSON.stringify([s.query.toLowerCase(), s.category, s.sort, s.site]);
  const old = kept.get(key);
  if (old) return old;
  const made = start(s);
  kept.set(key, made);
  if (kept.size > LIMIT) kept.delete(kept.keys().next().value!);
  return made;
}

function start(s: Search): Finder {
  const [skins, setSkins] = createSignal<CatalogueSkin[]>([]);
  const [busy, setBusy] = createSignal(false);
  const [done, setDone] = createSignal(false);
  const [error, setError] = createSignal<unknown>();
  const seen = new Set<string>();
  let cursor: string | undefined;
  const more = async () => {
    if (busy() || done()) return;
    setBusy(true);
    setError();
    try {
      // A page can turn out empty when nothing on it could be used.
      for (let tries = 0, fresh = 0; !fresh && !done() && tries < 5; tries++) {
        const page = await call("skins.catalogue", { ...s, cursor });
        const news = page.skins.filter((x) => !seen.has(x.id) && seen.add(x.id));
        fresh = news.length;
        if (fresh) setSkins([...skins(), ...news]);
        cursor = page.next ?? undefined;
        if (!cursor) setDone(true);
      }
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  void more();
  return { skins, busy, done, error, more: () => void more() };
}

export const foundName = (s: CatalogueSkin) => s.name ?? t("wardrobe.skinFrom", { site: siteOf(s) });
export const siteOf = (s: CatalogueSkin) => (s.site === "player" ? "Minecraft" : SITES[s.site]);
export const foundPath = (s: CatalogueSkin) => `/skin/catalogue/${s.id}.png`;

/** Paint on a skin of the core, given by the part of its address after `/skin/`. It is only saved when the person says so. */
export const paintOver = (id: string, name?: string, variant?: string) => navigate(`/wardrobe?${new URLSearchParams({ edit: id, ...(name && { name }), ...(variant && { arms: variant }) })}`);
