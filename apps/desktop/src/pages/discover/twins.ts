// Is this the same project on another catalogue? The same rules as `twins.rs` in the core: a similar
// name is never enough, the author or the source code has to be the same too.
import type { SearchHit } from "../../api/types";

export type Match = "same" | "unsure" | "different";
type Hit = Pick<SearchHit, "provider" | "kind" | "kinds" | "slug" | "title" | "author" | "loaders" | "sourceUrl">;

export const squash = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
const HOSTS = ["github.com", "gitlab.com", "codeberg.org", "bitbucket.org", "git.sr.ht"];
const PLATFORMS = ["fabric", "forge", "neoforge", "quilt", "bukkit", "spigot", "paper", "minecraft"];
const MARKS = ["[", "(", "【", "|", " - ", " – ", " — ", ": ", "»", "➤", "★", "⭐", "✅", "⚡"];

export function repository(url: string | null | undefined): string | undefined {
  try {
    const u = new URL(url ?? "");
    const host = u.hostname.replace(/^www\./, "");
    const [owner, name] = u.pathname.split("/").filter(Boolean);
    return HOSTS.includes(host) && owner && name ? `${host}/${owner}/${name.replace(/(\.git)+$/, "")}`.toLowerCase() : undefined;
  } catch {
    return undefined;
  }
}

/** What is left of a title without its advertising: `Geyser | Bedrock support [1.8-26.4]` is `geyser`. */
export function bare(title: string): string {
  let s = title.trim();
  for (;;) {
    const rest = /^[[(【].*?[\])】]+/u.exec(s);
    if (!rest || !squash(s.slice(rest[0].length))) break;
    s = s.slice(rest[0].length).trim();
  }
  s = s.replace(/^[^\p{L}\p{N}]+/u, "");
  const end = Math.min(s.length, ...MARKS.map((m) => s.indexOf(m)).filter((i) => i > 1));
  const words = s.slice(0, end).split(/\s+/).filter(Boolean);
  if (words.length > 2 && words.at(-2)!.toLowerCase() === "for" && PLATFORMS.includes(squash(words.at(-1)!))) words.splice(-2);
  // "Entity Culling Fabric/Forge". A single one can be part of the name.
  else if (words.length > 1 && words.at(-1)!.includes("/") && words.at(-1)!.split("/").every((w) => PLATFORMS.includes(squash(w)))) words.pop();
  return squash(words.join(" "));
}

export function compare(a: Hit, b: Hit): Match {
  if (a.provider === b.provider || !(a.kind === b.kind || a.kinds.includes(b.kind) || b.kinds.includes(a.kind))) return "different";
  // "Waystones (Fabric)" and "Waystones (Forge)" can be two projects of one author.
  if (a.kind === "mod" && a.loaders.length && b.loaders.length && !a.loaders.some((l) => b.loaders.includes(l))) return "different";
  const eq = (x: string, y: string) => !!squash(x) && squash(x) === squash(y);
  const [slug, title] = [eq(a.slug, b.slug), eq(a.title, b.title)];
  const [x, y] = [bare(a.title), bare(b.title)];
  const near = x.length > 2 && (x === y || x === squash(b.slug) || y === squash(a.slug));
  if (!slug && !title && !near) return "different";
  if (eq(a.author, b.author)) return "same";
  const [m, n] = [repository(a.sourceUrl), repository(b.sourceUrl)];
  if (m && n) return m === n ? "same" : "different";
  // One site may name the lead developer and the other a team called like the project.
  const team = [a, b].some((h) => eq(h.author, h.title));
  return slug && title && (team || !a.author || !b.author) ? "same" : "unsure";
}
