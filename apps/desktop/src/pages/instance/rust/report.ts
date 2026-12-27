// Reports to the author of a mod.
import type { HorizonMod } from "../../../api/types";

/** Folders of a person carry their name, which has no place in a public report. */
export const anonymous = (text: string) => text.replace(/([A-Z]:[\\/]+Users[\\/]+|\/(?:home|Users)\/)[^\\/\s"']+/gi, "$1…");

/** Where the author reads about problems, with the report already written. Nothing is sent by itself. */
export function reportUrl(m: Pick<HorizonMod, "name" | "version" | "source" | "details">, build: string): string | undefined {
  const repo = /^https:\/\/github\.com\/([\w.-]+)\/([\w.-]+)/.exec(m.source ?? "");
  if (!repo) return m.source ?? undefined;
  const body = [`${m.name} ${m.version} does not build for Horizon ${build}.`, "", "```", anonymous(m.details ?? "").slice(0, 1500), "```"].join("\n");
  return `https://github.com/${repo[1]}/${repo[2]!.replace(/\.git$/, "")}/issues/new?${new URLSearchParams({ title: `${m.name} ${m.version} does not build for Horizon ${build}`, body })}`;
}
