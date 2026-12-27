// Shapes of the `game`, `java`, `tuning` and `versions` methods used by this page. They mirror
// crates/pumice-game and can be replaced by the generated types once those include them.
import { callRaw } from "../../api/client";
import type { Loader, LoaderKind, LogLine, TaskInfo } from "../../api/types";
import { waitTask } from "../../lib/state";

export interface Text {
  key: string;
  en: string;
  args?: Record<string, unknown>;
}
export interface GameVersion {
  id: string;
  kind: "release" | "snapshot" | "beta" | "alpha" | "april_fools";
  releasedAt: number;
}
export interface LoaderList {
  kind: LoaderKind;
  versions: { version: string; stable: boolean }[];
  recommended?: string | null;
}
export interface JavaRuntime {
  path: string;
  version: string;
  major: number;
  arch: string;
  vendor: string;
  managed: boolean;
}
export interface JavaRequirement {
  major: number;
  arch: string;
  exact: boolean;
  runtime: JavaRuntime | null;
  customRejected: boolean;
  reason: Text;
}
export interface JvmFlag {
  arg: string;
  why: Text;
}
export interface Recommendation {
  heap: { minMb: number; maxMb: number } | null;
  preset: string;
  collector: string;
  java: number;
  flags: JvmFlag[];
  reasons: Text[];
  warnings: Text[];
}
export interface PresetInfo {
  id: string;
  title: Text;
  description: Text;
  flags: JvmFlag[];
}
export interface LogPage {
  lines: LogLine[];
  next: number;
  skipped: number;
}
export type LoaderChoice = Pick<Loader, "kind"> & { version?: string };

const isTask = (v: unknown): v is TaskInfo => !!v && typeof v === "object" && "id" in v && "state" in v && "kind" in v && "startedAt" in v;

/** Call any method. When it starts a task, wait for it and return what it produced. */
export async function run<T = unknown>(method: string, params: unknown): Promise<T> {
  const r = await callRaw(method, params);
  return (isTask(r) ? (await waitTask(r)).result : r) as T;
}
