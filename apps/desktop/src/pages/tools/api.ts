// Shapes of the `importers`, `packs`, `sync`, `timeline` and `java` methods used by the tools.
// They mirror the crates and can be replaced by the generated types once those include them.
import { ApiError, callRaw } from "../../api/client";
import type { Loader, TaskInfo } from "../../api/types";
import { waitTask } from "../../lib/state";

export interface Text {
  key: string;
  en: string;
  args?: Record<string, unknown>;
}

// ---- other launchers ----------------------------------------------------------------------

export interface FoundLauncher {
  launcher: string;
  name: string;
  path: string;
  instances: number;
  note?: Text | null;
}
export interface Foreign {
  id: string;
  name: string;
  path: string;
  /** Null when it cannot be imported. */
  mcVersion: string | null;
  loader: Loader | null;
  size: number | null;
  mods: number;
  worlds: number;
  lastPlayed: number | null;
  playTimeSecs: number;
  icon: string | null;
  group: string | null;
  /** The instance it became, when it was imported before. */
  imported: string | null;
  sharesWith: string[];
  warnings: Text[];
}
export interface ImportOutcome {
  sourceId: string;
  name: string;
  instance: string | null;
  bytes: number;
  warnings: Text[];
  error: { code: string; message: string; hint?: string; key?: string } | null;
}
export interface ImportResult {
  id: string | null;
  instances: ImportOutcome[];
}
export interface ImportRecord {
  id: string;
  at: number;
  launcher: string;
  path: string;
  instances: { id: string; name: string }[];
  settings: boolean;
  undoneAt: number | null;
}

// ---- packs --------------------------------------------------------------------------------

export interface PackSource {
  path?: string;
  url?: string;
  code?: string;
  provider?: string;
  project?: string;
  version?: string;
}
export interface ManualFile {
  path: string;
  name: string;
  reason: string;
  pageUrl: string | null;
  size: number | null;
}
export interface PackInfo {
  format: string;
  name: string;
  version: string | null;
  summary: string;
  mcVersion: string | null;
  loader: Loader | null;
  link: { followUrl?: string | null };
  fileCount: number;
  downloadSize: number;
  optional: { path: string; name: string; size?: number | null }[];
  needsManual: ManualFile[];
  unknownHosts: string[];
  warnings: Text[];
  incomplete: { code: string; message: string; hint?: string; key?: string } | null;
}
export interface ManualResult {
  resolved: string[];
  remaining: ManualFile[];
  folder: string;
}

// ---- shared settings ----------------------------------------------------------------------

export type SyncItem =
  | { type: "options"; categories?: string[]; keys?: string[]; except?: string[] }
  | { type: "resourcePacks" | "shaderPacks"; names?: string[] }
  | { type: "mods"; projects?: string[] }
  | { type: "config"; paths: string[] }
  | { type: "path"; path: string }
  | { type: "servers" | "datapacks" | "screenshots" | "schematics" };
export interface CatalogItem {
  item: SyncItem;
  title: Text;
  count: number;
  bytes: number;
  options: { key: string; value: string; category: string }[];
}
export interface SyncConflict {
  at: number;
  key: string;
  title: string;
  kept: string | null;
  keptFrom: string;
  lost: string | null;
  lostFrom: string;
}
export interface SyncGroup {
  id: string;
  name: string;
  mode: "live" | "once";
  members: string[];
  /** Every instance, also the ones made later. */
  everyone?: boolean;
  source: string;
  items: SyncItem[];
  paused: boolean;
  deletes: boolean;
  createdAt: number;
  lastSync: number | null;
  conflicts: SyncConflict[];
}
export interface SyncChange {
  key: string;
  title: string;
  before: string | null;
  after: string | null;
  skipped: Text | null;
}
export interface SyncReport {
  instances: { instance: string; name: string; changes: SyncChange[]; skipped: Text | null }[];
  conflicts: SyncConflict[];
  history: string | null;
}
export interface SyncPast {
  id: string;
  at: number;
  group: string | null;
  title: Text;
  instances: SyncReport["instances"];
  conflicts: SyncConflict[];
  undone: boolean;
}

// ---- calls --------------------------------------------------------------------------------

export const raw = <T>(method: string, params: unknown = {}) => callRaw(method, params) as Promise<T>;

/** Start a task, wait for it and return what it produced. */
export async function task<T>(method: string, params: unknown): Promise<T> {
  return (await waitTask((await callRaw(method, params)) as TaskInfo)).result as T;
}

/** The core is older than this page and does not know the method. */
export const isMissing = (e: unknown) => e instanceof ApiError && e.code === "not_found" && /^Unknown method/.test(e.message);

/** What somebody pasted: a code, or an address. */
export const sourceOf = (s: string): PackSource => (/^https?:\/\//i.test(s.trim()) ? { url: s.trim() } : { code: s.trim() });
export const importPath = (s: string) => {
  const x = sourceOf(s);
  return `/tools/import?${x.url ? "url" : "code"}=${encodeURIComponent((x.url ?? x.code)!)}`;
};
