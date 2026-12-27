import type { ApiEvent } from "../../../api/types";
import { bytes, duration, num, percent, t } from "../../../lib/i18n";

export const seconds = (ms: number) => t("lab.secs", { n: num(ms / 1000, ms < 10_000 ? 1 : 0) });
export const millis = (ms: number) => t("lab.ms", { n: num(ms, ms < 10 ? 1 : 0) });
export const fps = (n: number) => t("lab.fps", { n: num(n) });
/** About how long an experiment takes. */
export const about = (secs: number) => duration(Math.max(60, Math.round(secs / 60) * 60));

export function value(unit: string, metric: string, v: number): string {
  if (unit === "fps") return fps(v);
  if (unit === "mb") return bytes(v * 1048576);
  if (unit === "percent") return percent(v / 100, 1);
  return metric === "startup" ? seconds(v) : millis(v);
}

export function median(v: number[]): number | undefined {
  const s = [...v].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length ? (s.length % 2 ? s[m] : (s[m - 1]! + s[m]!) / 2) : undefined;
}

export const labChanged = (instance: string) => (e: ApiEvent) => e.type === "custom" && e.topic === "lab" && (e.payload as { instance?: string }).instance === instance;
/** The numbers of a run are in, or a run ended. */
export const runEnded = (instance: string) => (e: ApiEvent) =>
  (e.type === "game" && e.state.instance === instance && ["exited", "crashed"].includes(e.state.phase)) || (e.type === "custom" && e.topic === "insight.session");
