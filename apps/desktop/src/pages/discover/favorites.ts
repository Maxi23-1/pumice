// "Saved for later". Read once and shared by every card.
import { createSignal } from "solid-js";
import { call } from "../../api/client";
import type { ContentKind, FavoriteItem, SearchHit } from "../../api/types";
import { ApiError } from "../../api/client";
import { toastError } from "../../ui/kit";
import { asKind, keyOf } from "./model";

const [list, setList] = createSignal<FavoriteItem[]>();
const [error, setError] = createSignal<unknown>();
export { list as favorites, error as favoritesError };
let asked = false;

export async function loadFavorites(again = false) {
  if (asked && !again) return;
  asked = true;
  try {
    setList(await call("content.favorites"));
    setError();
  } catch (e) {
    asked = false;
    setError(e);
  }
}

export const isFavorite = (h: { provider: string; projectId: string }) => !!list()?.some((f) => keyOf(f.favorite) === keyOf(h));

export async function toggleFavorite(h: SearchHit) {
  const before = list() ?? [];
  const on = isFavorite(h);
  const { provider, projectId, kind, title, author } = h;
  // Shown at once, taken back when the core says no.
  setList(on ? before.filter((f) => keyOf(f.favorite) !== keyOf(h)) : [{ favorite: { provider, projectId, kind, title, author, addedAt: Date.now() }, hit: h }, ...before]);
  try {
    if (on) await call("content.removeFavorite", { provider, projectId });
    else await call("content.addFavorite", { provider, projectId, kind, title, author });
  } catch (e) {
    setList(before);
    toastError(e);
  }
}

// ---- as text, to move the list to another computer or to a friend ----------------------------

/** One address per line, which also works in a browser or a chat. */
export const exportText = () =>
  (list() ?? []).map((f) => `${f.hit?.title ?? f.favorite.title ?? f.favorite.projectId}\n${f.hit?.url ?? `pumice:${f.favorite.provider}/${f.favorite.kind}/${f.favorite.projectId}`}`).join("\n\n");

const ADDRESS = /https:\/\/modrinth\.com\/(mod|plugin|datapack|shader|resourcepack|modpack|project)\/([\w!@$()`.+,"'-]+)|pumice:(\w+)\/(\w+)\/([\w-]+)/g;
const FROM_URL: Record<string, ContentKind> = { shader: "shaderpack", project: "mod" };

/** Reads what `exportText` writes, or any text with Modrinth links in it. Returns how many were new. */
export async function importText(text: string): Promise<{ added: number; failed: number }> {
  let [added, failed] = [0, 0];
  const seen = new Set<string>();
  for (const m of text.matchAll(ADDRESS)) {
    // Punctuation is allowed in these names, but at the end it belongs to the sentence.
    const [provider, id] = m[2] ? ["modrinth", m[2].replace(/[.,!)"'`]+$/, "")] : [m[3]!, m[5]!];
    if (seen.has(`${provider}:${id}`)) continue;
    seen.add(`${provider}:${id}`);
    try {
      const { hit } = await call("content.project", { provider, projectId: id });
      if (isFavorite(hit)) continue;
      await call("content.addFavorite", { provider, projectId: hit.projectId, kind: hit.kind ?? asKind(FROM_URL[m[1]!] ?? m[4]), title: hit.title });
      added++;
    } catch (e) {
      if (e instanceof ApiError && e.code === "network") throw e;
      failed++;
    }
  }
  await loadFavorites(true);
  return { added, failed };
}
